//! The few things NexTM asks of Android itself: whether it may read all the
//! files on the device, and the settings page where the person allows that.
//! Everything else about reading manuals is the same on every system.

use jni::objects::{JObject, JValue};
use jni::JavaVM;
use std::sync::OnceLock;

/// The Java machine and the running activity, kept from start-up.
static HANDLES: OnceLock<(usize, usize)> = OnceLock::new();

/// The permission older Androids ask for to read the device's files.
const READ_FILES: &str = "android.permission.READ_EXTERNAL_STORAGE";

/// Keeps the Java machine and activity for later calls (done once at start-up).
pub fn init(vm: *mut std::ffi::c_void, activity: *mut std::ffi::c_void) {
    let _ = HANDLES.set((vm as usize, activity as usize));
}

/// Run `f` with a Java environment and the activity. Any Java error is
/// cleared and reported as `None`.
fn with_java<T>(
    f: impl FnOnce(&mut jni::JNIEnv, &JObject) -> jni::errors::Result<T>,
) -> Option<T> {
    let &(vm, activity) = HANDLES.get()?;
    let vm = unsafe { JavaVM::from_raw(vm as *mut jni::sys::JavaVM) }.ok()?;
    let mut env = vm.attach_current_thread().ok()?;
    let activity = unsafe { JObject::from_raw(activity as jni::sys::jobject) };
    let out = f(&mut env, &activity);
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_clear();
    }
    out.ok()
}

/// May NexTM read every folder? Older Androids (before 11) ask when the
/// program starts instead, so for them this is true.
pub fn has_all_files_access() -> bool {
    with_java(|env, activity| {
        let sdk = env.get_static_field("android/os/Build$VERSION", "SDK_INT", "I")?.i()?;
        if sdk < 30 {
            let name = env.new_string(READ_FILES)?;
            let granted = env
                .call_method(
                    activity,
                    "checkSelfPermission",
                    "(Ljava/lang/String;)I",
                    &[JValue::from(&name)],
                )?
                .i()?;
            return Ok(granted == 0);
        }
        env.call_static_method("android/os/Environment", "isExternalStorageManager", "()Z", &[])?
            .z()
    })
    // If Android cannot be asked, do not block the person with a warning.
    .unwrap_or(true)
}

/// Open Android's settings page where the person allows NexTM to read all
/// files. The answer is not returned: the person comes back to the program.
pub fn open_all_files_settings() {
    let _ = with_java(|env, activity| {
        let sdk = env.get_static_field("android/os/Build$VERSION", "SDK_INT", "I")?.i()?;
        if sdk < 30 {
            // Android 10 and older ask with a small box in the program.
            let name = env.new_string(READ_FILES)?;
            let list = env.new_object_array(1, "java/lang/String", &name)?;
            env.call_method(
                activity,
                "requestPermissions",
                "([Ljava/lang/String;I)V",
                &[JValue::from(&list), JValue::Int(7)],
            )?;
            return Ok(());
        }
        let page = |env: &mut jni::JNIEnv, action: &str, with_app: bool| -> jni::errors::Result<()> {
            let action = env.new_string(action)?;
            let intent = if with_app {
                let package = env
                    .call_method(activity, "getPackageName", "()Ljava/lang/String;", &[])?
                    .l()?;
                let package: String = env.get_string(&package.into())?.into();
                let uri_text = env.new_string(format!("package:{package}"))?;
                let uri = env
                    .call_static_method(
                        "android/net/Uri",
                        "parse",
                        "(Ljava/lang/String;)Landroid/net/Uri;",
                        &[JValue::from(&uri_text)],
                    )?
                    .l()?;
                env.new_object(
                    "android/content/Intent",
                    "(Ljava/lang/String;Landroid/net/Uri;)V",
                    &[JValue::from(&action), JValue::from(&uri)],
                )?
            } else {
                env.new_object(
                    "android/content/Intent",
                    "(Ljava/lang/String;)V",
                    &[JValue::from(&action)],
                )?
            };
            env.call_method(
                activity,
                "startActivity",
                "(Landroid/content/Intent;)V",
                &[JValue::from(&intent)],
            )?;
            Ok(())
        };
        if page(env, "android.settings.MANAGE_APP_ALL_FILES_ACCESS_PERMISSION", true).is_err() {
            if env.exception_check().unwrap_or(false) {
                let _ = env.exception_clear();
            }
            page(env, "android.settings.MANAGE_ALL_FILES_ACCESS_PERMISSION", false)?;
        }
        Ok(())
    });
}

/// How tall the on-screen keyboard is right now, in pixels (0 when it is
/// not showing or Android cannot say). The window is not resized for the
/// keyboard; the touch interface lifts what is being typed into above it.
pub fn keyboard_height() -> f32 {
    with_java(|env, activity| {
        let sdk = env.get_static_field("android/os/Build$VERSION", "SDK_INT", "I")?.i()?;
        if sdk < 30 {
            return Ok(0.0);
        }
        let window = env
            .call_method(activity, "getWindow", "()Landroid/view/Window;", &[])?
            .l()?;
        let decor = env
            .call_method(&window, "getDecorView", "()Landroid/view/View;", &[])?
            .l()?;
        let insets = env
            .call_method(&decor, "getRootWindowInsets", "()Landroid/view/WindowInsets;", &[])?
            .l()?;
        if insets.is_null() {
            return Ok(0.0);
        }
        let ime = env
            .call_static_method("android/view/WindowInsets$Type", "ime", "()I", &[])?
            .i()?;
        let found = env
            .call_method(&insets, "getInsets", "(I)Landroid/graphics/Insets;", &[JValue::Int(ime)])?
            .l()?;
        let bottom = env.get_field(&found, "bottom", "I")?.i()?;
        Ok(bottom.max(0) as f32)
    })
    .unwrap_or(0.0)
}

/// A short tick under the finger, as Android gives when a press is held long enough to
/// open a menu. Android may refuse it (some devices turn touch feedback off); nothing
/// else depends on it.
pub fn tick() {
    let _ = with_java(|env, activity| {
        let window = env
            .call_method(activity, "getWindow", "()Landroid/view/Window;", &[])?
            .l()?;
        let decor = env
            .call_method(&window, "getDecorView", "()Landroid/view/View;", &[])?
            .l()?;
        // HapticFeedbackConstants.LONG_PRESS
        env.call_method(&decor, "performHapticFeedback", "(I)Z", &[JValue::Int(0)])?;
        Ok(())
    });
}

/// Asks Android not to move or resize the window when the keyboard comes up
/// ("adjust nothing"). The manifest cannot say this for a native activity, so
/// it is asked for at start-up; if Android refuses (this runs off the main
/// thread) the window behaves as it did, and the touch layout still keeps
/// what is typed in above the keyboard.
pub fn keep_window_still() {
    let _ = with_java(|env, activity| {
        let window = env
            .call_method(activity, "getWindow", "()Landroid/view/Window;", &[])?
            .l()?;
        // SOFT_INPUT_ADJUST_NOTHING
        env.call_method(&window, "setSoftInputMode", "(I)V", &[JValue::Int(0x30)])?;
        Ok(())
    });
}
