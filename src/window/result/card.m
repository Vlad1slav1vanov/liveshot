#import <AppKit/AppKit.h>
#import <CoreGraphics/CoreGraphics.h>
#import <QuartzCore/QuartzCore.h>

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
