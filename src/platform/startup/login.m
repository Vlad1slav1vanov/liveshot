#import <AppKit/AppKit.h>
#import <CoreServices/CoreServices.h>
#import <ServiceManagement/ServiceManagement.h>

bool ls_login_launch(void) {
    NSAppleEventDescriptor *event = NSAppleEventManager.sharedAppleEventManager.currentAppleEvent;
    return event.eventID == kAEOpenApplication &&
        ([event paramDescriptorForKeyword:keyAELaunchedAsLogInItem] != nil ||
         [event paramDescriptorForKeyword:keyAEPropData].enumCodeValue == keyAELaunchedAsLogInItem);
}

int ls_login_status(void) {
    if (![NSBundle.mainBundle.bundleIdentifier isEqualToString:@"io.github.Vlad1slav1vanov.Liveshot"])
        return -1;
    switch (SMAppService.mainAppService.status) {
        case SMAppServiceStatusNotRegistered: return 0;
        case SMAppServiceStatusEnabled: return 1;
        case SMAppServiceStatusRequiresApproval: return 2;
        default: return -1;
    }
}

char *ls_login_set(bool enabled) {
    @autoreleasepool {
        if (ls_login_status() < 0)
            return strdup("Откройте распакованное приложение Liveshot.app.");
        NSError *error = nil;
        SMAppService *service = SMAppService.mainAppService;
        BOOL ok = enabled ? [service registerAndReturnError:&error]
                          : [service unregisterAndReturnError:&error];
        if (ok) return NULL;
        return strdup((error.localizedDescription ?: @"Не удалось изменить автозапуск").UTF8String);
    }
}

void ls_login_free(char *error) { free(error); }
void ls_login_settings(void) { [SMAppService openSystemSettingsLoginItems]; }
