use parking_lot::Mutex;
use std::{
    collections::HashMap,
    hash::{Hash, Hasher},
    path::PathBuf,
    sync::Arc,
};
use tauri::{AppHandle, Manager};

#[derive(Default)]
pub struct AppIconCache {
    locks: Mutex<HashMap<String, Arc<Mutex<()>>>>,
}
#[tauri::command]
pub async fn get_application_icon(app: AppHandle, id: String) -> Result<Option<String>, String> {
    if !id.starts_with("app:") {
        return Ok(None);
    }
    let row = crate::commands::system_search::resolve_command(&id)?;
    tauri::async_runtime::spawn_blocking(move || {
        let path = PathBuf::from(&row.subtitle);
        let metadata = std::fs::metadata(&path).map_err(|e| e.to_string())?;
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        path.hash(&mut hash);
        "64px-v1".hash(&mut hash);
        metadata.modified().ok().hash(&mut hash);
        let key = format!("{:016x}", hash.finish());
        let destination = app
            .path()
            .app_cache_dir()
            .map_err(|e| e.to_string())?
            .join("app-icons")
            .join(format!("{key}.png"));
        let cache = app.state::<AppIconCache>();
        let lock = cache.locks.lock().entry(key).or_default().clone();
        let _guard = lock.lock();
        if destination.is_file() {
            return Ok(Some(destination.to_string_lossy().into_owned()));
        }
        std::fs::create_dir_all(destination.parent().unwrap()).map_err(|e| e.to_string())?;
        #[cfg(target_os = "macos")]
        {
            let (tx, rx) = std::sync::mpsc::sync_channel(1);
            let output = destination.clone();
            app.run_on_main_thread(move || {
                let _ = tx.send(extract_icon(&path, &output));
            })
            .map_err(|e| e.to_string())?;
            rx.recv().map_err(|e| e.to_string())??;
            Ok(Some(destination.to_string_lossy().into_owned()))
        }
        #[cfg(not(target_os = "macos"))]
        {
            Ok(None)
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(target_os = "macos")]
fn extract_icon(path: &std::path::Path, output: &std::path::Path) -> Result<(), String> {
    use objc2::{msg_send, runtime::AnyObject};
    use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
    // Called exclusively on the AppKit main thread. Returned objects are used
    // within the autorelease pool and never escape across threads.
    objc2::rc::autoreleasepool(|_| unsafe {
        let workspace: *mut AnyObject = msg_send![objc2::class!(NSWorkspace), sharedWorkspace];
        let input = NSString::from_str(&path.to_string_lossy());
        let image: *mut AnyObject = msg_send![workspace, iconForFile: &*input];
        if image.is_null() {
            return Err("No application icon available".into());
        }
        let color_space = NSString::from_str("NSDeviceRGBColorSpace");
        let bitmap: *mut AnyObject = msg_send![objc2::class!(NSBitmapImageRep), alloc];
        let bitmap: *mut AnyObject = msg_send![bitmap,
            initWithBitmapDataPlanes: std::ptr::null_mut::<*mut u8>(),
            pixelsWide: 64isize, pixelsHigh: 64isize,
            bitsPerSample: 8isize, samplesPerPixel: 4isize,
            hasAlpha: true, isPlanar: false, colorSpaceName: &*color_space,
            bytesPerRow: 0isize, bitsPerPixel: 0isize
        ];
        let bitmap =
            objc2::rc::Retained::from_raw(bitmap).ok_or("Cannot allocate application icon")?;
        let context: *mut AnyObject = msg_send![objc2::class!(NSGraphicsContext), graphicsContextWithBitmapImageRep: &*bitmap];
        if context.is_null() {
            return Err("Cannot create icon drawing context".into());
        }
        let _: () = msg_send![objc2::class!(NSGraphicsContext), saveGraphicsState];
        let _: () = msg_send![objc2::class!(NSGraphicsContext), setCurrentContext: context];
        let rect = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(64.0, 64.0));
        let source = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(0.0, 0.0));
        let _: () = msg_send![image, drawInRect: rect, fromRect: source, operation: 2usize, fraction: 1.0f64];
        let _: () = msg_send![objc2::class!(NSGraphicsContext), restoreGraphicsState];
        let properties: *mut AnyObject = msg_send![objc2::class!(NSDictionary), dictionary];
        let png: *mut AnyObject =
            msg_send![&*bitmap, representationUsingType: 4usize, properties: properties];
        if png.is_null() {
            return Err("Cannot encode application icon".into());
        }
        let destination = NSString::from_str(&output.to_string_lossy());
        let written: bool = msg_send![png, writeToFile: &*destination, atomically: true];
        if written {
            Ok(())
        } else {
            Err("Cannot save application icon".into())
        }
    })
}
