#import <AppKit/AppKit.h>
#import <CoreGraphics/CoreGraphics.h>
#import <QuartzCore/QuartzCore.h>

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
