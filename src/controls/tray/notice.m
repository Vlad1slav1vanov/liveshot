#import <AppKit/AppKit.h>
#import <CoreGraphics/CoreGraphics.h>

@interface LSRecordingNotice : NSObject <NSWindowDelegate>
@property(strong) NSAlert *alert;
@property(strong) NSURL *folder;
@end

// Own the nonmodal result window until the user dismisses it or a newer result arrives.
static LSRecordingNotice *currentNotice;
@implementation LSRecordingNotice
- (void)closeNotice:(id)sender {
    [self.alert.window orderOut:nil];
    if (currentNotice == self)
        currentNotice = nil;
}
- (void)openFolder:(id)sender {
    NSURL *url = self.folder;
    [self closeNotice:nil];
    [NSWorkspace.sharedWorkspace openURL:url];
}
- (void)windowWillClose:(NSNotification *)note {
    if (currentNotice == self)
        currentNotice = nil;
}
@end

void ls_notify_saved(const char *path, const char *reason) {
    [currentNotice closeNotice:nil];
    LSRecordingNotice *notice = [LSRecordingNotice new];
    NSURL *file = [NSURL fileURLWithFileSystemRepresentation:path isDirectory:NO relativeToURL:nil];
    notice.folder = file.URLByDeletingLastPathComponent;
    notice.alert = [NSAlert new];
    notice.alert.messageText = reason ? @"Фрагмент записи сохранён" : @"Запись сохранена";
    notice.alert.informativeText =
        reason ? [NSString stringWithFormat:@"%s\n%@", reason, file.path] : file.path;
    NSButton *open = [notice.alert addButtonWithTitle:@"Открыть папку"];
    NSButton *close = [notice.alert addButtonWithTitle:@"Закрыть"];
    [notice.alert layout];
    open.target = notice;
    open.action = @selector(openFolder:);
    close.target = notice;
    close.action = @selector(closeNotice:);
    NSWindow *window = notice.alert.window;
    window.title = @"Liveshot";
    window.delegate = notice;
    window.level = NSFloatingWindowLevel;
    NSRect screen = NSScreen.mainScreen.visibleFrame;
    [window
        setFrameTopLeftPoint:NSMakePoint(NSMaxX(screen) - window.frame.size.width - 16, NSMaxY(screen) - 16)];
    currentNotice = notice;
    [window orderFrontRegardless];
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
