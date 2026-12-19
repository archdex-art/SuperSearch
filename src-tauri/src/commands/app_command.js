// Executed by osascript -l JavaScript. User input is argv, never script source.
ObjC.import("AppKit");
ObjC.import("ApplicationServices");

function attribute(element, name) {
    const result = Ref();
    if ($.AXUIElementCopyAttributeValue(element, $(name), result) !== 0) return null;
    return ObjC.castRefToObject(result[0]);
}
function textAttribute(element, name) {
    const value = attribute(element, name);
    return value === null ? "" : ObjC.unwrap(value);
}
function focusedInput(appElement) {
    const input = attribute(appElement, "AXFocusedUIElement");
    if (input === null) return null;
    const role = textAttribute(input, "AXRole");
    return ["AXTextArea", "AXTextField", "AXComboBox"].includes(role)
        && textAttribute(input, "AXEnabled") ? input : null;
}
function requireFrontmost(app) {
    if (!app.active) throw new Error("The target app lost focus. No further input was sent.");
}
function waitFor(check, attempts) {
    for (let i = 0; i < attempts; i++) {
        const value = check();
        if (value) return value;
        delay(0.05);
    }
    return null;
}
function run(argv) {
    const appName = argv[0], task = argv[1];
    if (!appName || !task) throw new Error("An app and a task are required.");
    if (!$.AXIsProcessTrusted()) throw new Error("Allow SuperSearch in System Settings > Privacy & Security > Accessibility and Automation, then retry.");
    const target = Application(appName);
    const bundleID = target.id();
    target.activate();
    const app = waitFor(function () {
        const apps = $.NSRunningApplication.runningApplicationsWithBundleIdentifier($(bundleID));
        if (apps.count === 0) return null;
        const candidate = apps.objectAtIndex(0);
        return candidate.active ? candidate : null;
    }, 100);
    if (!app) throw new Error("The target app did not become active.");
    const ax = $.AXUIElementCreateApplication(app.processIdentifier);
    const events = Application("System Events");
    const chatGPT = appName.toLowerCase() === "chatgpt" || bundleID === "com.openai.chat";
    if (chatGPT) {
        requireFrontmost(app);
        events.keystroke("n", { using: "command down" });
        // Let the new-chat keyboard event complete before inspecting its composer.
        delay(0.15);
    }
    const input = waitFor(function () {
        requireFrontmost(app);
        return focusedInput(ax);
    }, 100);
    if (!input) throw new Error("The app opened, but no editable input is focused. Focus its message or search field and retry.");
    requireFrontmost(app);
    // Direct AX references avoid System Events' stale index paths in web composers.
    // Value assignment preserves Unicode/newlines without changing the clipboard.
    const status = $.AXUIElementSetAttributeValue(input, $("AXValue"), $(task));
    if (status !== 0) {
        if (/[\r\n\t]/.test(task)) throw new Error("This input does not support multiline task delivery. Nothing was submitted.");
        events.keystroke(task);
    }
    const received = waitFor(function () {
        requireFrontmost(app);
        return textAttribute(input, "AXValue").includes(task);
    }, 40);
    if (!received) throw new Error("The app did not accept the task text. Nothing was submitted.");
    requireFrontmost(app);
    const current = focusedInput(ax);
    if (!current || !$.CFEqual(current, input)) throw new Error("The input focus changed. Nothing was submitted.");
    events.keyCode(36);
    if (chatGPT) {
        const submitted = waitFor(function () {
            requireFrontmost(app);
            const composer = focusedInput(ax);
            return composer && !textAttribute(composer, "AXValue").includes(task);
        }, 60);
        if (!submitted) throw new Error("The prompt reached ChatGPT, but submission was not confirmed. Check the composer before retrying.");
        return "ChatGPT prompt submitted";
    }
    return "Task entered and Return sent";
}
