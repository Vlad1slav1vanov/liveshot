#import <AppKit/AppKit.h>
#import <CoreGraphics/CoreGraphics.h>

@interface LSClickMonitor : NSObject
@property(nonatomic, strong) id token;
@property(nonatomic) BOOL failed;
@end
@implementation LSClickMonitor
@end

// Global monitors see events delivered to *other* apps. Our settings, status
// menu and stop button are local events. Never install a local monitor.
void *ls_watch_clicks(void (^pressed)(double, double, double)) {
    if (!NSThread.isMainThread) return NULL;
    NSEventMask down = NSEventMaskLeftMouseDown | NSEventMaskRightMouseDown |
                       NSEventMaskOtherMouseDown;
    LSClickMonitor *monitor = [LSClickMonitor new];
    __weak LSClickMonitor *observer = monitor;
    monitor.token = [NSEvent addGlobalMonitorForEventsMatchingMask:down
        handler:^(NSEvent *event) {
            LSClickMonitor *active = observer;
            if (!active || active.failed) return;
            CGEventRef cg = event.CGEvent;
            if (!cg) {
                active.failed = YES;
                return;
            }
            // Quartz, unlike NSEvent.locationInWindow, has a top-left origin.
            CGPoint point = CGEventGetLocation(cg);
            double age = NSProcessInfo.processInfo.systemUptime - event.timestamp;
            pressed(point.x, point.y, MAX(age, 0.0));
        }];
    if (!monitor.token) return NULL;
    return (__bridge_retained void *)monitor;
}

bool ls_clicks_available(void *monitor) {
    return !((__bridge LSClickMonitor *)monitor).failed;
}

void ls_unwatch_clicks(void *monitor) {
    LSClickMonitor *active = (__bridge_transfer LSClickMonitor *)monitor;
    [NSEvent removeMonitor:active.token];
}
