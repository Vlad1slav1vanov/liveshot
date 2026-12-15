#import <AVFoundation/AVFoundation.h>
#import <CoreMedia/CoreMedia.h>
#import <ScreenCaptureKit/ScreenCaptureKit.h>

typedef void (*FrameCallback)(void *, const uint8_t *, size_t, size_t, size_t);
typedef void (*AudioCallback)(void *, bool, int64_t, uint32_t, const float *, const float *, size_t, size_t, bool);

static char *message(NSString *text) { return strdup(text.UTF8String ?: "Ошибка захвата"); }
static int64_t ticks(CMTime time) {
    return CMTimeConvertScale(time, 10000000, kCMTimeRoundingMethod_Default).value;
}
int64_t ls_host_time(void) { return ticks(CMClockGetTime(CMClockGetHostTimeClock())); }

@interface LSVideoCapture
    : NSObject <SCStreamOutput, SCStreamDelegate, AVCaptureAudioDataOutputSampleBufferDelegate>
@property(strong) SCStream *stream;
@property(strong) AVCaptureSession *mic;
@property(strong) dispatch_queue_t queue;
@property(strong) id frame;
@property(strong) NSMutableArray *micPackets;
@property(strong) NSMutableArray *systemPackets;
@property BOOL micLostPackets;
@property BOOL systemLostPackets;
@property(copy) NSString *failure;
@property CGDirectDisplayID display;
@property BOOL hasScreen;
@property BOOL hasAudio;
- (void)close;
@end

@implementation LSVideoCapture
- (instancetype)init {
    if ((self = [super init])) {
        _queue = dispatch_queue_create("liveshot.capture", DISPATCH_QUEUE_SERIAL);
        _micPackets = [NSMutableArray array];
        _systemPackets = [NSMutableArray array];
    }
    return self;
}
- (void)append:(CMSampleBufferRef)sample microphone:(BOOL)mic {
    NSMutableArray *list = mic ? self.micPackets : self.systemPackets;
    if (list.count >= 128) {
        [list removeObjectAtIndex:0];
        if (mic)
            self.micLostPackets = YES;
        else
            self.systemLostPackets = YES;
    }
    [list addObject:(__bridge id)sample];
}
- (void)stream:(SCStream *)stream
    didOutputSampleBuffer:(CMSampleBufferRef)sample
                   ofType:(SCStreamOutputType)type {
    if (!CMSampleBufferIsValid(sample))
        return;
    if (type == SCStreamOutputTypeAudio) {
        [self append:sample microphone:NO];
    } else if (type == SCStreamOutputTypeScreen && CMSampleBufferGetImageBuffer(sample)) {
        NSArray *items = (__bridge NSArray *)CMSampleBufferGetSampleAttachmentsArray(sample, false);
        NSNumber *status = items.firstObject[SCStreamFrameInfoStatus];
        if (status && status.integerValue == SCFrameStatusComplete)
            self.frame = (__bridge id)sample;
    }
}
- (void)captureOutput:(AVCaptureOutput *)output
    didOutputSampleBuffer:(CMSampleBufferRef)sample
           fromConnection:(AVCaptureConnection *)connection {
    [self append:sample microphone:YES];
}
- (void)stream:(SCStream *)stream didStopWithError:(NSError *)error {
    dispatch_async(self.queue, ^{
        if ([error.domain isEqualToString:SCStreamErrorDomain] &&
            (error.code == SCStreamErrorNoCaptureSource || error.code == SCStreamErrorNoDisplayList)) {
            self.failure = @"Исходный монитор записи недоступен";
        } else {
            self.failure = [@"Монитор записи: " stringByAppendingString:error.localizedDescription];
        }
    });
}
- (void)micFailed:(NSNotification *)note {
    NSError *error = note.userInfo[AVCaptureSessionErrorKey];
    dispatch_async(self.queue, ^{
        self.failure =
            error ? [@"Микрофон: " stringByAppendingString:error.localizedDescription] : @"Микрофон отключён";
    });
}
- (void)close {
    [NSNotificationCenter.defaultCenter removeObserver:self];
    [self.mic stopRunning];
    self.mic = nil;
    if (self.hasAudio)
        [self.stream removeStreamOutput:self type:SCStreamOutputTypeAudio error:NULL];
    if (self.hasScreen)
        [self.stream removeStreamOutput:self type:SCStreamOutputTypeScreen error:NULL];
    self.stream = nil;
}
- (NSString *)startMic {
    AVAuthorizationStatus status = [AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeAudio];
    if (status == AVAuthorizationStatusNotDetermined) {
        dispatch_semaphore_t reply = dispatch_semaphore_create(0);
        [AVCaptureDevice requestAccessForMediaType:AVMediaTypeAudio
                                 completionHandler:^(BOOL granted) {
                                     (void)granted;
                                     dispatch_semaphore_signal(reply);
                                 }];
        dispatch_semaphore_wait(reply, dispatch_time(DISPATCH_TIME_NOW, 30 * NSEC_PER_SEC));
        status = [AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeAudio];
    }
    if (status != AVAuthorizationStatusAuthorized)
        return @"Разрешите доступ к микрофону в настройках конфиденциальности macOS";
    AVCaptureDevice *device = [AVCaptureDevice defaultDeviceWithMediaType:AVMediaTypeAudio];
    if (!device)
        return @"Микрофон по умолчанию недоступен";
    NSError *error = nil;
    AVCaptureDeviceInput *input = [AVCaptureDeviceInput deviceInputWithDevice:device error:&error];
    self.mic = [AVCaptureSession new];
    AVCaptureAudioDataOutput *output = [AVCaptureAudioDataOutput new];
    output.audioSettings = @{
        AVFormatIDKey : @(kAudioFormatLinearPCM),
        AVSampleRateKey : @48000,
        AVNumberOfChannelsKey : @1,
        AVLinearPCMBitDepthKey : @32,
        AVLinearPCMIsFloatKey : @YES,
        AVLinearPCMIsNonInterleaved : @NO
    };
    if (!input || ![self.mic canAddInput:input])
        return error.localizedDescription ?: @"Микрофон недоступен";
    [self.mic addInput:input];
    if (![self.mic canAddOutput:output])
        return @"Не удалось открыть поток микрофона";
    [output setSampleBufferDelegate:self queue:self.queue];
    [self.mic addOutput:output];
    NSNotificationCenter *center = NSNotificationCenter.defaultCenter;
    [center addObserver:self
               selector:@selector(micFailed:)
                   name:AVCaptureSessionRuntimeErrorNotification
                 object:self.mic];
    [center addObserver:self
               selector:@selector(micFailed:)
                   name:AVCaptureDeviceWasDisconnectedNotification
                 object:device];
    [self.mic startRunning];
    return self.mic.running ? nil : @"Микрофон не начал запись";
}
@end

// Synchronous entry points are called only by the recording worker. The capture
// queue retains at most one video frame, and the worker owns each drained batch.
char *ls_capture_open(uint32_t displayID, bool system, bool mic, bool cursor, bool requireExclusion,
                      void **out, uint32_t *width, uint32_t *height) {
    @autoreleasepool {
        if (!CGPreflightScreenCaptureAccess() && !CGRequestScreenCaptureAccess())
            return message(@"Разрешите Liveshot запись экрана и системного звука в настройках "
                           @"конфиденциальности macOS, затем откройте приложение снова.");
        dispatch_semaphore_t contentReady = dispatch_semaphore_create(0);
        __block SCShareableContent *content;
        __block NSError *error;
        [SCShareableContent
            getShareableContentExcludingDesktopWindows:NO
                                   onScreenWindowsOnly:NO
                                     completionHandler:^(SCShareableContent *value, NSError *e) {
                                         content = value;
                                         error = e;
                                         dispatch_semaphore_signal(contentReady);
                                     }];
        if (dispatch_semaphore_wait(contentReady, dispatch_time(DISPATCH_TIME_NOW, 10 * NSEC_PER_SEC)))
            return message(@"Истекло время ожидания ScreenCaptureKit");
        SCDisplay *display = nil;
        for (SCDisplay *d in content.displays)
            if (d.displayID == displayID) {
                display = d;
                break;
            }
        if (!display)
            return message(error.localizedDescription ?: @"Монитор записи отключён");
        // The border is created after the first frame and a disconnected
        // monitor may move existing controls. Exclude our process throughout.
        NSMutableArray<SCRunningApplication *> *excluded = [NSMutableArray array];
        for (SCRunningApplication *app in content.applications)
            if (app.processID == NSProcessInfo.processInfo.processIdentifier)
                [excluded addObject:app];
        if (requireExclusion && !excluded.count)
            return message(@"Не удалось исключить окна Liveshot из записи GIF");
        SCContentFilter *filter = [[SCContentFilter alloc] initWithDisplay:display
                                                    excludingApplications:excluded
                                                         exceptingWindows:@[]];
        SCStreamConfiguration *config = [SCStreamConfiguration new];
        config.width = lround(filter.contentRect.size.width * filter.pointPixelScale);
        config.height = lround(filter.contentRect.size.height * filter.pointPixelScale);
        config.showsCursor = cursor;
        config.pixelFormat = kCVPixelFormatType_32BGRA;
        config.colorSpaceName = kCGColorSpaceITUR_709;
        config.minimumFrameInterval = CMTimeMake(1, 30);
        config.queueDepth = 3;
        config.capturesAudio = system;
        config.sampleRate = 48000;
        config.channelCount = 2;
        LSVideoCapture *capture = [LSVideoCapture new];
        capture.display = displayID;
        capture.stream = [[SCStream alloc] initWithFilter:filter configuration:config delegate:capture];
        if (![capture.stream addStreamOutput:capture
                                        type:SCStreamOutputTypeScreen
                          sampleHandlerQueue:capture.queue
                                       error:&error])
            return message(error.localizedDescription);
        capture.hasScreen = YES;
        if (system && ![capture.stream addStreamOutput:capture
                                                  type:SCStreamOutputTypeAudio
                                    sampleHandlerQueue:capture.queue
                                                 error:&error]) {
            [capture close];
            return message([@"Системный звук: " stringByAppendingString:error.localizedDescription]);
        }
        capture.hasAudio = system;
        if (mic) {
            NSString *failure = [capture startMic];
            if (failure) {
                [capture close];
                return message([@"Микрофон: " stringByAppendingString:failure]);
            }
        }
        dispatch_semaphore_t started = dispatch_semaphore_create(0);
        [capture.stream startCaptureWithCompletionHandler:^(NSError *e) {
            error = e;
            dispatch_semaphore_signal(started);
        }];
        if (dispatch_semaphore_wait(started, dispatch_time(DISPATCH_TIME_NOW, 10 * NSEC_PER_SEC)) || error) {
            [capture.stream stopCaptureWithCompletionHandler:nil];
            [capture close];
            return message(error.localizedDescription ?: @"ScreenCaptureKit не начал запись");
        }
        *width = (uint32_t)config.width;
        *height = (uint32_t)config.height;
        *out = (__bridge_retained void *)capture;
        return NULL;
    }
}

static NSString *readAudio(CMSampleBufferRef sample, bool mic, bool lost, CMClockRef clock, void *ctx,
                           AudioCallback audio) {
    const AudioStreamBasicDescription *f =
        CMAudioFormatDescriptionGetStreamBasicDescription(CMSampleBufferGetFormatDescription(sample));
    if (!f || f->mFormatID != kAudioFormatLinearPCM || !(f->mFormatFlags & kAudioFormatFlagIsFloat) ||
        f->mBitsPerChannel != 32 || !f->mChannelsPerFrame)
        return @"Неподдерживаемый формат звука";
    AVAudioFormat *format = [[AVAudioFormat alloc] initWithStreamDescription:f];
    CMItemCount count = CMSampleBufferGetNumSamples(sample);
    if (!count)
        return nil;
    AVAudioPCMBuffer *pcm = [[AVAudioPCMBuffer alloc] initWithPCMFormat:format
                                                          frameCapacity:(AVAudioFrameCount)count];
    if (!pcm)
        return @"Не удалось выделить аудиобуфер";
    pcm.frameLength = (AVAudioFrameCount)count;
    if (CMSampleBufferCopyPCMDataIntoAudioBufferList(sample, 0, (int32_t)count, pcm.mutableAudioBufferList) !=
        noErr)
        return @"Не удалось прочитать звуковые сэмплы";
    CMTime pts = CMSampleBufferGetPresentationTimeStamp(sample);
    if (clock)
        pts = CMSyncConvertTime(pts, clock, CMClockGetHostTimeClock());
    if (!CMTIME_IS_NUMERIC(pts) || !pcm.floatChannelData)
        return @"Недопустимая временная метка звука";
    float *const *channels = pcm.floatChannelData;
    audio(ctx, mic, ticks(pts), (uint32_t)f->mSampleRate, channels[0],
          channels[f->mChannelsPerFrame > 1 ? 1 : 0], pcm.stride, (size_t)count, lost);
    return nil;
}

char *ls_capture_poll(void *handle, void *ctx, FrameCallback video, AudioCallback audio) {
    @autoreleasepool {
        LSVideoCapture *capture = (__bridge LSVideoCapture *)handle;
        BOOL displayOnline = CGDisplayIsOnline(capture.display);
        __block id frame;
        __block NSArray *mic, *system;
        __block BOOL lostMic = NO, lostSystem = NO;
        __block NSString *failure;
        dispatch_sync(capture.queue, ^{
            if (video) {
                frame = capture.frame;
                capture.frame = nil;
            }
            if (audio) {
                mic = capture.micPackets;
                capture.micPackets = [NSMutableArray array];
                system = capture.systemPackets;
                capture.systemPackets = [NSMutableArray array];
                lostMic = capture.micLostPackets;
                lostSystem = capture.systemLostPackets;
                capture.micLostPackets = NO;
                capture.systemLostPackets = NO;
            }
            failure = capture.failure;
        });
        NSString *streamFailure = failure;
        for (id packet in system) {
            failure = readAudio((__bridge CMSampleBufferRef)packet, false, lostSystem, nil, ctx, audio);
            lostSystem = NO;
            if (failure)
                return message([@"Системный звук: " stringByAppendingString:failure]);
        }
        for (id packet in mic) {
            failure = readAudio((__bridge CMSampleBufferRef)packet, true, lostMic, capture.mic.synchronizationClock,
                                ctx, audio);
            lostMic = NO;
            if (failure)
                return message([@"Микрофон: " stringByAppendingString:failure]);
        }
        if (!displayOnline)
            return message(@"Монитор записи отключён");
        if (streamFailure)
            return message(streamFailure);
        if (frame) {
            CVPixelBufferRef pixels = CMSampleBufferGetImageBuffer((__bridge CMSampleBufferRef)frame);
            if (CVPixelBufferLockBaseAddress(pixels, kCVPixelBufferLock_ReadOnly) != kCVReturnSuccess)
                return message(@"Не удалось прочитать кадр");
            video(ctx, CVPixelBufferGetBaseAddress(pixels), CVPixelBufferGetBytesPerRow(pixels),
                  CVPixelBufferGetWidth(pixels), CVPixelBufferGetHeight(pixels));
            CVPixelBufferUnlockBaseAddress(pixels, kCVPixelBufferLock_ReadOnly);
        }
        return NULL;
    }
}

void ls_capture_close(void *handle) {
    @autoreleasepool {
        LSVideoCapture *capture = (__bridge_transfer LSVideoCapture *)handle;
        dispatch_semaphore_t stopped = dispatch_semaphore_create(0);
        [capture.stream stopCaptureWithCompletionHandler:^(NSError *error) {
            (void)error;
            dispatch_semaphore_signal(stopped);
        }];
        dispatch_semaphore_wait(stopped, dispatch_time(DISPATCH_TIME_NOW, 3 * NSEC_PER_SEC));
        [capture close];
    }
}
