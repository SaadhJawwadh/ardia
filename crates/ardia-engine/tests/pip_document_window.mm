#import "ArdiaPictureInPictureInternal.h"

#import <objc/runtime.h>

#include <cstdio>

static NSMutableArray<NSDictionary *> *gEmitted;
static __weak NSWindow *gChromeWindow;

void ACPiPEmit(NSDictionary *event) { [gEmitted addObject:event]; }

uint64_t ACPiPTabIdent(ArdiaCoreTab *tab) { return tab ? 7 : 0; }

extern "C" bool ardia_bridge_background_guard_installed(void) { return true; }

@interface ACFakeTab : NSObject
@end

@implementation ACFakeTab
- (NSString *)url {
  return @"https://meet.example/";
}
@end

static int gFailures;

static void Expect(bool held, const char *what) {
  printf("%s %s\n", held ? "ok" : "FAILED", what);
  if (!held) gFailures++;
}

static BOOL ChromeFramelessWindow(id, SEL, NSWindow *window) { return window && window == gChromeWindow; }

static void FakeChromeClasses() {
  Class core = objc_allocateClassPair(NSObject.class, "ArdiaCoreWindow", 0);
  class_addMethod(object_getClass(core), @selector(isChromeFramelessWindow:), (IMP)ChromeFramelessWindow, "B@:@");
  objc_registerClassPair(core);
  objc_registerClassPair(objc_allocateClassPair(NSView.class, "RenderWidgetHostViewCocoa", 0));
  objc_registerClassPair(objc_allocateClassPair(NSWindow.class, "NativeWidgetMacFramelessNSWindow", 0));
}

static NSWindow *DocumentWindow() {
  Class frameless = NSClassFromString(@"NativeWidgetMacFramelessNSWindow");
  NSWindow *window = [[frameless alloc] initWithContentRect:NSMakeRect(40, 40, 320, 180)
                                                 styleMask:NSWindowStyleMaskBorderless
                                                   backing:NSBackingStoreBuffered
                                                     defer:NO];
  window.releasedWhenClosed = NO;
  window.alphaValue = 0;
  window.ignoresMouseEvents = YES;
  window.level = NSFloatingWindowLevel;
  window.collectionBehavior = NSWindowCollectionBehaviorCanJoinAllSpaces;
  Class page = NSClassFromString(@"RenderWidgetHostViewCocoa");
  [window.contentView addSubview:[[page alloc] initWithFrame:window.contentView.bounds]];
  gChromeWindow = window;
  [window orderFront:nil];
  return window;
}

static BOOL EmittedDocumentEntry() {
  for (NSDictionary *event in gEmitted)
    if ([event[@"name"] isEqual:@"pictureInPicture"] && [event[@"payload"][@"kind"] isEqual:@"document"]) return YES;
  return NO;
}

int main() {
  @autoreleasepool {
    gEmitted = [NSMutableArray array];
    FakeChromeClasses();
    [NSApplication sharedApplication];
    ardia_pip::Install();
    NSWindow *window = DocumentWindow();
    ArdiaCoreTab *tab = (ArdiaCoreTab *)[ACFakeTab new];

    Expect(window.visible && ardia_pip::IsChromeDocumentPictureInPicture(window) && ardia_pip::IsChromeFloatingWindow(window),
           "the stand-in window reads as Chrome's document Picture in Picture");
    Expect(ardia_pip::JoinsFullScreenSpaces(window), "Chrome's floating window answers as a nonactivating panel before it opens");
    Expect(!ardia_pip::PreventsActivation(window), "a fresh document window still activates the app");

    ardia_pip::TabChangedPictureInPicture(tab, @{@"active" : @YES, @"kind" : @"document"});
    Expect(EmittedDocumentEntry(), "the document window is found and reported");
    Expect(ardia_pip::PreventsActivation(window), "a press or drag on the document window leaves the app in the back");
    Expect(ardia_pip::JoinsFullScreenSpaces(window), "the document window still joins full-screen Spaces");

    BOOL fromOtherApp = YES;
    Expect(!ardia_pip::TabRequestedActivationFor(tab, NO, &fromOtherApp) && !fromOtherApp,
           "the page's own activation request is left to the page");

    const NSInteger activationsBefore = ardia_pip::gActivations;
    Expect(ardia_pip::TabRequestedActivationFor(tab, YES, &fromOtherApp), "Back to Tab from the document window is handled");
    Expect(ardia_pip::gActivations == activationsBefore + 1, "Back to Tab from the document window activates the app");
    Expect(fromOtherApp == !NSApp.isActive, "Back to Tab reports whether it came from another app");

    ardia_pip::TabChangedPictureInPicture(tab, @{@"active" : @NO, @"kind" : @"document", @"closedBy" : @"user"});
    Expect(!ardia_pip::TabRequestedActivationFor(tab, YES, &fromOtherApp), "a closed document window is not brought back to");

    ArdiaCoreTab *videoTab = (ArdiaCoreTab *)[ACFakeTab new];
    ardia_pip::TabChangedPictureInPicture(videoTab, @{@"active" : @YES, @"kind" : @"video"});
    const NSInteger activationsBeforeVideo = ardia_pip::gActivations;
    Expect(!ardia_pip::TabRequestedActivationFor(videoTab, YES, &fromOtherApp) && ardia_pip::gActivations == activationsBeforeVideo,
           "a video PiP without its window is left to the video Back to Tab path");
    ardia_pip::TabChangedPictureInPicture(videoTab, @{@"active" : @NO, @"kind" : @"video", @"closedBy" : @"user"});

    [window close];
    printf("%d failed\n", gFailures);
    return gFailures ? 1 : 0;
  }
}
