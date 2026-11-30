// WordSnap native shim — macOS Vision OCR、屏幕枚举、权限预检、
// 全屏检测、非激活窗口。由 build.rs 编译（Objective-C++ / ARC）。
#import <Foundation/Foundation.h>
#import <AppKit/AppKit.h>
#import <Vision/Vision.h>
#import <ApplicationServices/ApplicationServices.h>
#import <CoreGraphics/CoreGraphics.h>
#import <Security/Security.h>

// ---------------- 权限 ----------------

extern "C" bool vs_have_screen_capture(void) {
    if (@available(macOS 10.15, *)) {
        return CGPreflightScreenCaptureAccess();
    }
    return true;
}

// 发起系统授权请求；系统已授权时立即返回 true（无需重启）。
extern "C" bool vs_request_screen_capture(void) {
    if (@available(macOS 10.15, *)) {
        return CGRequestScreenCaptureAccess();
    }
    return true;
}

// 当前二进制的 cdhash（十六进制）。ad-hoc 签名的 TCC 身份就是它，
// 重建后 cdhash 变化 → 旧授权失效，但系统设置里的开关仍是「开」。
extern "C" char* vs_code_cdhash(void) {
    @autoreleasepool {
        SecCodeRef code = NULL;
        if (SecCodeCopySelf(kSecCSDefaultFlags, &code) != errSecSuccess || !code)
            return strdup("");
        CFDictionaryRef info = NULL;
        OSStatus st = SecCodeCopySigningInformation(code, kSecCSSigningInformation, &info);
        CFRelease(code);
        if (st != errSecSuccess || !info) return strdup("");
        NSString* hex = @"";
        CFDataRef unique = (CFDataRef)CFDictionaryGetValue(info, kSecCodeInfoUnique);
        if (unique) {
            NSMutableString* s = [NSMutableString string];
            const UInt8* b = CFDataGetBytePtr(unique);
            CFIndex n = CFDataGetLength(unique);
            for (CFIndex i = 0; i < n; i++) [s appendFormat:@"%02x", b[i]];
            hex = s;
        }
        CFRelease(info);
        return strdup(hex.UTF8String);
    }
}

extern "C" bool vs_is_trusted_ax(void) {
    return AXIsProcessTrusted();
}

extern "C" void vs_prompt_trusted_ax(void) {
    NSDictionary* opts = @{ (__bridge id)kAXTrustedCheckOptionPrompt : @YES };
    AXIsProcessTrustedWithOptions((__bridge CFDictionaryRef)opts);
}

// ---------------- JSON 工具 ----------------

static void json_escape(NSMutableString* out, NSString* s) {
    [out appendString:@"\""];
    for (NSUInteger i = 0; i < s.length; i++) {
        unichar c = [s characterAtIndex:i];
        switch (c) {
            case '"':  [out appendString:@"\\\""]; break;
            case '\\': [out appendString:@"\\\\"]; break;
            case '\n': [out appendString:@"\\n"];  break;
            case '\r': [out appendString:@"\\r"];  break;
            case '\t': [out appendString:@"\\t"];  break;
            default:
                if (c < 0x20) [out appendFormat:@"\\u%04x", c];
                else [out appendFormat:@"%C", c];
        }
    }
    [out appendString:@"\""];
}

// ---------------- 显示器 ----------------
// [{id,index,x,y,w,h,scale,pxW,pxH,main}]（点单位，全局左上原点）

extern "C" char* vs_displays(void) {
    @autoreleasepool {
        uint32_t maxN = 16, n = 0;
        CGDirectDisplayID ids[16];
        if (CGGetActiveDisplayList(maxN, ids, &n) != kCGErrorSuccess || n == 0)
            return strdup("[]");

        NSMutableDictionary<NSNumber*, NSNumber*>* scales = [NSMutableDictionary dictionary];
        for (NSScreen* sc in NSScreen.screens) {
            NSNumber* num = sc.deviceDescription[@"NSScreenNumber"];
            if (num) scales[num] = @(sc.backingScaleFactor);
        }

        NSMutableString* s = [NSMutableString stringWithString:@"["];
        for (uint32_t i = 0; i < n; i++) {
            CGRect b = CGDisplayBounds(ids[i]);
            double scale = scales[@(ids[i])] ? scales[@(ids[i])].doubleValue : 1.0;
            if (i) [s appendString:@","];
            [s appendFormat:
                @"{\"id\":%u,\"index\":%u,\"x\":%g,\"y\":%g,\"w\":%g,\"h\":%g,"
                 "\"scale\":%g,\"pxW\":%ld,\"pxH\":%ld,\"main\":%@}",
                ids[i], i, b.origin.x, b.origin.y, b.size.width, b.size.height,
                scale, (long)CGDisplayPixelsWide(ids[i]), (long)CGDisplayPixelsHigh(ids[i]),
                (i == CGMainDisplayID()) ? @"true" : @"false"];
        }
        [s appendString:@"]"];
        return strdup(s.UTF8String);
    }
}

// 鼠标所在显示器（active list 下标），未知则 0。
extern "C" int vs_mouse_display(void) {
    @autoreleasepool {
        CGPoint loc = NSEvent.mouseLocation;
        for (NSScreen* sc in NSScreen.screens) {
            if (NSPointInRect(loc, sc.frame)) {
                NSNumber* num = sc.deviceDescription[@"NSScreenNumber"];
                if (!num) continue;
                uint32_t did = num.unsignedIntValue;
                uint32_t maxN = 16, n = 0;
                CGDirectDisplayID ids[16];
                if (CGGetActiveDisplayList(maxN, ids, &n) == kCGErrorSuccess) {
                    for (uint32_t i = 0; i < n; i++)
                        if (ids[i] == did) return (int)i;
                }
            }
        }
        return 0;
    }
}

// 全屏启发式：有非本进程的全屏普通层窗口（排除系统进程）。
extern "C" bool vs_any_fullscreen(long ownPid) {
    @autoreleasepool {
        static NSSet<NSString*>* blacklist = nil;
        static dispatch_once_t once;
        dispatch_once(&once, ^{
            blacklist = [NSSet setWithArray:@[
                @"Dock", @"WindowManager", @"ControlCenter", @"WallpaperAgent",
                @"Spotlight", @"loginwindow", @"Notification Center",
                @"NotificationCenter", @"SystemUIServer", @"Finder"
            ]];
        });
        NSArray<NSDictionary*>* wins = (__bridge_transfer NSArray*)CGWindowListCopyWindowInfo(
            kCGWindowListOptionOnScreenOnly, kCGNullWindowID);
        for (NSDictionary* w in wins) {
            long layer = [w[(id)kCGWindowLayer] longValue];
            if (layer != 0) continue;
            pid_t pid = (pid_t)[w[(id)kCGWindowOwnerPID] intValue];
            if ((long)pid == ownPid) continue;
            NSString* owner = w[(id)kCGWindowOwnerName] ?: @"";
            if ([blacklist containsObject:owner]) continue;
            CGRect b;
            if (!CGRectMakeWithDictionaryRepresentation(
                    (__bridge CFDictionaryRef)w[(id)kCGWindowBounds], &b))
                continue;
            if (b.size.width < 800 || b.size.height < 500) continue;
            for (NSScreen* sc in NSScreen.screens) {
                if (b.size.width >= sc.frame.size.width * 0.98 &&
                    b.size.height >= sc.frame.size.height * 0.98) {
                    return true;
                }
            }
        }
        return false;
    }
}

// ---------------- 窗口 ----------------

extern "C" void vs_show_no_activate(void* win) {
    @autoreleasepool {
        if (!win) return;
        NSWindow* w = (__bridge NSWindow*)win;
        [w orderFrontRegardless];
    }
}

extern "C" void vs_hide_window(void* win) {
    @autoreleasepool {
        if (!win) return;
        NSWindow* w = (__bridge NSWindow*)win;
        [w orderOut:nil];
    }
}

// 激活应用（把窗口带到前台；Accessory 策略下打开主窗口时调用）。
extern "C" void vs_activate_app(void) {
    @autoreleasepool {
        [NSApp activateIgnoringOtherApps:YES];
    }
}

// ---------------- OCR ----------------
// 返回 malloc JSON: {"lines":[{"text","x","y","h"}]} 或 {"error":..}
// x/y/h 为图像比例（y 自顶部）。langs: 0=en, 1=en+zh。

static char* ocr_cgimage(CGImageRef img, int withChinese);

extern "C" char* vs_ocr_png(const char* path, int withChinese) {
    @autoreleasepool {
        NSString* p = [NSString stringWithUTF8String:path];
        CGImageSourceRef src = CGImageSourceCreateWithURL(
            (__bridge CFURLRef)[NSURL fileURLWithPath:p], NULL);
        if (!src) return strdup("{\"error\":\"file not found\"}");
        CGImageRef img = CGImageSourceCreateImageAtIndex(src, 0, NULL);
        CFRelease(src);
        if (!img) return strdup("{\"error\":\"bad image\"}");
        char* r = ocr_cgimage(img, withChinese);
        CGImageRelease(img);
        return r;
    }
}

extern "C" char* vs_ocr_rgba(const uint8_t* data, long long len, int w, int h,
                             int rowBytes, int withChinese) {
    @autoreleasepool {
        if (!data || w <= 0 || h <= 0) return strdup("{\"error\":\"bad size\"}");
        CGDataProviderRef prov = CGDataProviderCreateWithData(NULL, data, (size_t)len, NULL);
        CGColorSpaceRef cs = CGColorSpaceCreateDeviceRGB();
        CGImageRef img = CGImageCreate(
            w, h, 8, 32, (size_t)rowBytes, cs,
            (CGBitmapInfo)(kCGBitmapByteOrder32Big | kCGImageAlphaPremultipliedLast),
            prov, NULL, false, kCGRenderingIntentDefault);
        CGDataProviderRelease(prov);
        CGColorSpaceRelease(cs);
        if (!img) return strdup("{\"error\":\"image\"}");
        char* r = ocr_cgimage(img, withChinese);
        CGImageRelease(img);
        return r;
    }
}

static char* ocr_cgimage(CGImageRef img, int withChinese) {
    @autoreleasepool {
        VNRecognizeTextRequest* req = [[VNRecognizeTextRequest alloc] init];
        req.recognitionLevel = VNRequestTextRecognitionLevelAccurate;
        req.usesLanguageCorrection = YES;
        req.recognitionLanguages = withChinese ? @[ @"en-US", @"zh-Hans" ] : @[ @"en-US" ];

        VNImageRequestHandler* handler =
            [[VNImageRequestHandler alloc] initWithCGImage:img options:@{}];
        NSError* err = nil;
        if (![handler performRequests:@[ req ] error:&err]) {
            NSMutableString* m = [NSMutableString stringWithString:@"{\"error\":"];
            json_escape(m, err.localizedDescription ?: @"ocr failed");
            [m appendString:@"}"];
            return strdup(m.UTF8String);
        }

        NSArray<VNRecognizedTextObservation*>* obs = req.results;
        NSArray* sorted = [obs sortedArrayUsingComparator:^NSComparisonResult(
            VNRecognizedTextObservation* a, VNRecognizedTextObservation* b) {
            CGFloat ay = 1.0 - (a.boundingBox.origin.y + a.boundingBox.size.height);
            CGFloat by = 1.0 - (b.boundingBox.origin.y + b.boundingBox.size.height);
            if (ay < by - 0.004) return NSOrderedAscending;
            if (ay > by + 0.004) return NSOrderedDescending;
            if (a.boundingBox.origin.x < b.boundingBox.origin.x) return NSOrderedAscending;
            if (a.boundingBox.origin.x > b.boundingBox.origin.x) return NSOrderedDescending;
            return NSOrderedSame;
        }];

        NSMutableString* out = [NSMutableString stringWithString:@"{\"lines\":["];
        BOOL first = YES;
        NSUInteger i = 0;
        while (i < sorted.count) {
            VNRecognizedTextObservation* o = sorted[i];
            NSMutableString* lineText = [NSMutableString string];
            CGFloat lineY = 1.0 - (o.boundingBox.origin.y + o.boundingBox.size.height);
            CGFloat lineX = o.boundingBox.origin.x;
            CGFloat lineH = o.boundingBox.size.height;
            CGFloat top = lineY + lineH;
            while (i < sorted.count) {
                VNRecognizedTextObservation* c = sorted[i];
                CGFloat cy = 1.0 - (c.boundingBox.origin.y + c.boundingBox.size.height);
                CGFloat cBot = 1.0 - c.boundingBox.origin.y;
                if (cy < top && cBot > lineY) { // 同一行：垂直区间重叠
                    if (lineText.length) [lineText appendString:@" "];
                    [lineText appendString:[c topCandidates:1].firstObject.string];
                    lineH = fmax(lineH, c.boundingBox.size.height);
                    i++;
                } else break;
            }
            if (!first) [out appendString:@","];
            first = NO;
            [out appendString:@"{\"text\":"];
            json_escape(out, lineText);
            [out appendFormat:@",\"x\":%.4f,\"y\":%.4f,\"h\":%.4f}", lineX, lineY, lineH];
        }
        [out appendString:@"]}"];
        return strdup(out.UTF8String);
    }
}

extern "C" void vs_free(void* p) {
    if (p) free(p);
}
