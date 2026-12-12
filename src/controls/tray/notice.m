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

static CGDirectDisplayID menuDisplay;
void *ls_watch_record_menu(void *menu) {
    id observer = [NSNotificationCenter.defaultCenter
        addObserverForName:NSMenuDidBeginTrackingNotification
                    object:(__bridge NSMenu *)menu
                     queue:nil
                usingBlock:^(NSNotification *note) {
                    (void)note;
                    CGEventRef event = CGEventCreate(NULL);
                    uint32_t count = 0;
                    menuDisplay = 0;
                    if (event) {
                        CGGetDisplaysWithPoint(CGEventGetLocation(event), 1, &menuDisplay, &count);
                        CFRelease(event);
                    }
                }];
    return (__bridge_retained void *)observer;
}
void ls_unwatch_record_menu(void *observer) {
    [NSNotificationCenter.defaultCenter removeObserver:(__bridge_transfer id)observer];
}
uint32_t ls_record_menu_display(void) { return menuDisplay; }

void ls_position_card(void *view) {
    NSWindow *window = [(__bridge NSView *)view window];
    NSScreen *screen = NSScreen.mainScreen;
    for (NSScreen *candidate in NSScreen.screens) {
        if (NSPointInRect(NSEvent.mouseLocation, candidate.frame)) {
            screen = candidate;
            break;
        }
    }
    NSRect work = screen.visibleFrame;
    window.hasShadow = YES;
    window.opaque = NO;
    window.backgroundColor = NSColor.clearColor;
    window.contentView.wantsLayer = YES;
    window.contentView.layer.cornerRadius = 12;
    window.contentView.layer.masksToBounds = YES;
    [window setFrameTopLeftPoint:NSMakePoint(MAX(NSMinX(work), NSMaxX(work) - window.frame.size.width - 16), NSMaxY(work) - 16)];
}

void ls_show_card(void *view) {
    NSWindow *window = [(__bridge NSView *)view window];
    [window orderFrontRegardless];
}
