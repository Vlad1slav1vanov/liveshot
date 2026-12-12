#import <AVFoundation/AVFoundation.h>

@interface LSVideoWriter : NSObject
@property(strong) AVAssetWriter *file;
@property(strong) AVAssetWriterInput *video;
@property(strong) AVAssetWriterInput *audio;
@property(strong) AVAssetWriterInputPixelBufferAdaptor *pixels;
@property(strong) AVAudioFormat *pcm;
@end
@implementation LSVideoWriter
@end

static char *failure(NSString *reason) { return strdup(reason.UTF8String ?: "Ошибка кодирования MP4"); }

char *ls_writer_open(const char *path, uint32_t width, uint32_t height, bool audio, void **out) {
    @autoreleasepool {
        NSURL *url = [NSURL fileURLWithFileSystemRepresentation:path isDirectory:NO relativeToURL:nil];
        NSError *error = nil;
        LSVideoWriter *state = [LSVideoWriter new];
        state.file = [[AVAssetWriter alloc] initWithURL:url fileType:AVFileTypeMPEG4 error:&error];
        if (!state.file)
            return failure(error.localizedDescription);
        NSDictionary *settings = @{
            AVVideoCodecKey : AVVideoCodecTypeH264,
            AVVideoWidthKey : @(width),
            AVVideoHeightKey : @(height),
            AVVideoColorPropertiesKey : @{
                AVVideoColorPrimariesKey : AVVideoColorPrimaries_ITU_R_709_2,
                AVVideoTransferFunctionKey : AVVideoTransferFunction_ITU_R_709_2,
                AVVideoYCbCrMatrixKey : AVVideoYCbCrMatrix_ITU_R_709_2
            },
            AVVideoCompressionPropertiesKey : @{
                AVVideoExpectedSourceFrameRateKey : @30,
                AVVideoAllowFrameReorderingKey : @NO,
                AVVideoAverageBitRateKey : @(MAX(1500000, MIN(50000000, (int64_t)width * height * 5)))
            }
        };
        state.video = [AVAssetWriterInput assetWriterInputWithMediaType:AVMediaTypeVideo
                                                         outputSettings:settings];
        state.video.expectsMediaDataInRealTime = YES;
        state.pixels = [AVAssetWriterInputPixelBufferAdaptor
            assetWriterInputPixelBufferAdaptorWithAssetWriterInput:state.video
                                       sourcePixelBufferAttributes:@{
                                           (id)
                                           kCVPixelBufferPixelFormatTypeKey : @(kCVPixelFormatType_32BGRA),
                                           (id)kCVPixelBufferWidthKey : @(width),
                                           (id)kCVPixelBufferHeightKey : @(height),
                                           (id)kCVPixelBufferIOSurfacePropertiesKey : @{}
                                       }];
        if (![state.file canAddInput:state.video])
            return failure(@"Кодировщик H.264 недоступен для этого размера");
        [state.file addInput:state.video];
        if (audio) {
            state.pcm = [[AVAudioFormat alloc] initWithCommonFormat:AVAudioPCMFormatInt16
                                                         sampleRate:48000
                                                           channels:2
                                                        interleaved:YES];
            state.audio = [AVAssetWriterInput assetWriterInputWithMediaType:AVMediaTypeAudio
                                                             outputSettings:@{
                                                                 AVFormatIDKey : @(kAudioFormatMPEG4AAC),
                                                                 AVSampleRateKey : @48000,
                                                                 AVNumberOfChannelsKey : @2,
                                                                 AVEncoderBitRateKey : @160000
                                                             }
                                                           sourceFormatHint:state.pcm.formatDescription];
            state.audio.expectsMediaDataInRealTime = YES;
            if (![state.file canAddInput:state.audio])
                return failure(@"Кодировщик AAC недоступен");
            [state.file addInput:state.audio];
        }
        if (![state.file startWriting])
            return failure(state.file.error.localizedDescription);
        [state.file startSessionAtSourceTime:kCMTimeZero];
        *out = (__bridge_retained void *)state;
        return NULL;
    }
}

static bool ready(LSVideoWriter *state, AVAssetWriterInput *input) {
    // Backpressure stays on the worker. A stalled or failed writer must release the session.
    NSTimeInterval until = NSProcessInfo.processInfo.systemUptime + 3;
    while (!input.readyForMoreMediaData && state.file.status == AVAssetWriterStatusWriting &&
           NSProcessInfo.processInfo.systemUptime < until)
        [NSThread sleepForTimeInterval:0.002];
    return input.readyForMoreMediaData && state.file.status == AVAssetWriterStatusWriting;
}

char *ls_writer_video(void *handle, const uint8_t *bgra, size_t width, size_t height, int64_t pts) {
    @autoreleasepool {
        LSVideoWriter *state = (__bridge LSVideoWriter *)handle;
        if (!ready(state, state.video))
            return failure(state.file.error.localizedDescription ?: @"Кодировщик видео не принимает кадры");
        CVPixelBufferRef buffer = NULL;
        CVPixelBufferPoolRef pool = state.pixels.pixelBufferPool;
        if (!pool || CVPixelBufferPoolCreatePixelBuffer(NULL, pool, &buffer) != kCVReturnSuccess)
            return failure(@"Не удалось выделить кадр H.264");
        bool ok = CVPixelBufferLockBaseAddress(buffer, 0) == kCVReturnSuccess;
        if (ok) {
            size_t stride = CVPixelBufferGetBytesPerRow(buffer);
            uint8_t *base = CVPixelBufferGetBaseAddress(buffer);
            for (size_t y = 0; y < height; y++)
                memcpy(base + y * stride, bgra + y * width * 4, width * 4);
            CVPixelBufferUnlockBaseAddress(buffer, 0);
            CVBufferSetAttachment(buffer, kCVImageBufferColorPrimariesKey,
                                  kCVImageBufferColorPrimaries_ITU_R_709_2,
                                  kCVAttachmentMode_ShouldPropagate);
            CVBufferSetAttachment(buffer, kCVImageBufferTransferFunctionKey,
                                  kCVImageBufferTransferFunction_ITU_R_709_2,
                                  kCVAttachmentMode_ShouldPropagate);
            ok = [state.pixels appendPixelBuffer:buffer withPresentationTime:CMTimeMake(pts, 10000000)];
        }
        CVPixelBufferRelease(buffer);
        return ok ? NULL : failure(state.file.error.localizedDescription);
    }
}

char *ls_writer_audio(void *handle, const int16_t *pcm, size_t count, int64_t start) {
    @autoreleasepool {
        LSVideoWriter *state = (__bridge LSVideoWriter *)handle;
        if (!ready(state, state.audio))
            return failure(state.file.error.localizedDescription ?: @"Кодировщик AAC не принимает звук");
        size_t length = count * 4, stride = 4;
        CMBlockBufferRef block = NULL;
        CMSampleBufferRef sample = NULL;
        CMTime one = CMTimeMake(1, 48000);
        CMSampleTimingInfo timing = {one, CMTimeMake(start, 48000), kCMTimeInvalid};
        OSStatus rc =
            CMBlockBufferCreateWithMemoryBlock(NULL, NULL, length, NULL, NULL, 0, length, 0, &block);
        if (!rc)
            rc = CMBlockBufferReplaceDataBytes(pcm, block, 0, length);
        if (!rc)
            rc = CMSampleBufferCreateReady(NULL, block, state.pcm.formatDescription, (CMItemCount)count, 1,
                                           &timing, 1, &stride, &sample);
        bool ok = !rc && [state.audio appendSampleBuffer:sample];
        if (sample)
            CFRelease(sample);
        if (block)
            CFRelease(block);
        return ok ? NULL
                  : failure(state.file.error.localizedDescription
                                ?: @"Не удалось передать PCM в кодировщик AAC");
    }
}

char *ls_writer_finish(void *handle, int64_t end) {
    @autoreleasepool {
        LSVideoWriter *state = (__bridge LSVideoWriter *)handle;
        [state.file endSessionAtSourceTime:CMTimeMake(end, 10000000)];
        [state.video markAsFinished];
        [state.audio markAsFinished];
        dispatch_semaphore_t done = dispatch_semaphore_create(0);
        [state.file finishWritingWithCompletionHandler:^{
            dispatch_semaphore_signal(done);
        }];
        dispatch_semaphore_wait(done, DISPATCH_TIME_FOREVER);
        return state.file.status == AVAssetWriterStatusCompleted
                   ? NULL
                   : failure(state.file.error.localizedDescription);
    }
}
void ls_writer_close(void *handle) {
    @autoreleasepool {
        LSVideoWriter *state = (__bridge_transfer LSVideoWriter *)handle;
        if (state.file.status == AVAssetWriterStatusWriting)
            [state.file cancelWriting];
    }
}
