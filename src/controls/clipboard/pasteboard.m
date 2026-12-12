#import <AppKit/AppKit.h>
#import <CoreGraphics/CoreGraphics.h>
#import <QuartzCore/QuartzCore.h>

// Copy the bytes before leaving Rust. No window or file owns the pasteboard data.
static bool publishPNG(NSPasteboard *board, const uint8_t *bytes, size_t count) {
    NSData *image = [NSData dataWithBytes:bytes length:count];
    if (!image) return false;
    [board clearContents];
    return [board setData:image forType:NSPasteboardTypePNG];
}

bool ls_copy_png(const uint8_t *bytes, size_t count) {
    return publishPNG(NSPasteboard.generalPasteboard, bytes, count);
}

// Native round-trip check using an isolated pasteboard. Never replace the
// user's clipboard in the test suite.
bool ls_check_png(const uint8_t *bytes, size_t count, size_t width, size_t height) {
    @autoreleasepool {
        NSPasteboard *board = NSPasteboard.pasteboardWithUniqueName;
        bool written = false;
        @autoreleasepool { written = publishPNG(board, bytes, count); }
        NSData *data = [board dataForType:NSPasteboardTypePNG];
        NSBitmapImageRep *image = [NSBitmapImageRep imageRepWithData:data];
        bool ok = written && image.pixelsWide == (NSInteger)width && image.pixelsHigh == (NSInteger)height &&
            data.length == count && memcmp(data.bytes, bytes, count) == 0;
        [board releaseGlobally];
        return ok;
    }
}

static bool publishText(NSPasteboard *board, const char *text) {
    NSString *path = [NSString stringWithUTF8String:text];
    if (!path) return false;
    [board clearContents];
    return [board setString:path forType:NSPasteboardTypeString];
}

bool ls_copy_path(const char *text) {
    return publishText(NSPasteboard.generalPasteboard, text);
}

bool ls_check_text(const char *text) {
    @autoreleasepool {
        NSPasteboard *board = NSPasteboard.pasteboardWithUniqueName;
        bool written = publishText(board, text);
        NSString *result = [board stringForType:NSPasteboardTypeString];
        bool ok = written && [result isEqualToString:[NSString stringWithUTF8String:text]];
        [board releaseGlobally];
        return ok;
    }
}
