const { test } = require('node:test');
const assert = require('node:assert/strict');
const { readFileSync } = require('node:fs');
const { join } = require('node:path');
const { runInNewContext } = require('node:vm');
const source = readFileSync(join(__dirname, 'app_command.js'), 'utf8');

// Model the native AX boundary, not the delivery algorithm. Tests execute the
// shipped script; real ChatGPT/UI verification is also required on macOS.
function host(options = {}) {
    const app = { active: true, processIdentifier: 1 };
    const input = { AXRole: 'AXTextArea', AXEnabled: true, AXValue: '' };
    const ax = {};
    let elapsed = 0, readyAt = 0;
    const state = { activated: false, submissions: [], newChats: 0, writes: 0 };
    const api = value => value;
    Object.assign(api, {
        AXIsProcessTrusted: () => options.trusted !== false,
        NSRunningApplication: { runningApplicationsWithBundleIdentifier: () => ({ count: 1, objectAtIndex: () => app }) },
        AXUIElementCreateApplication: () => ax,
        AXUIElementCopyAttributeValue: (element, name, result) => {
            if (element === ax && name === 'AXFocusedUIElement') {
                if (elapsed < readyAt || options.noInput) return -25212;
                result[0] = input;
            } else result[0] = element[name];
            return 0;
        },
        AXUIElementSetAttributeValue: (element, name, value) => {
            state.writes++;
            if (!options.rejectText) element[name] = value;
            if (options.loseFocusAfterWrite) app.active = false;
            return 0;
        },
        CFEqual: (a, b) => a === b,
    });
    const events = {
        keystroke: (text, modifiers) => {
            if (text === 'n' && modifiers) {
                state.newChats++;
                readyAt = elapsed + 0.8;
                input.AXValue = '';
            } else input.AXValue += text;
        },
        keyCode: code => {
            assert.equal(code, 36);
            state.submissions.push(input.AXValue);
            if (!options.rejectSubmit) input.AXValue = '';
        },
    };
    const context = {
        $: api, Ref: () => [],
        ObjC: { import() {}, unwrap: value => value, castRefToObject: value => value },
        Application: name => name === 'System Events' ? events : { id: () => 'com.openai.chat', activate: () => { state.activated = true; } },
        delay: duration => { elapsed += duration; },
    };
    runInNewContext(source, context);
    return { state, input, run: () => context.run(['ChatGPT', 'what is regression']) };
}

test('waits for the new chat composer before delivering and submitting', () => {
    const native = host();
    assert.equal(native.run(), 'ChatGPT prompt submitted');
    assert.equal(native.state.newChats, 1);
    assert.deepEqual(native.state.submissions, ['what is regression']);
});
test('does not launch an app without Accessibility permission', () => {
    const native = host({ trusted: false });
    assert.throws(native.run, /Accessibility/);
    assert.equal(native.state.activated, false);
});
test('does not type or submit when no editable input becomes ready', () => {
    const native = host({ noInput: true });
    assert.throws(native.run, /no editable input/);
    assert.equal(native.state.writes, 0);
    assert.deepEqual(native.state.submissions, []);
});
test('does not submit text that the composer failed to accept', () => {
    const native = host({ rejectText: true });
    assert.throws(native.run, /did not accept/);
    assert.deepEqual(native.state.submissions, []);
});
test('does not send Return to another application after focus changes', () => {
    const native = host({ loseFocusAfterWrite: true });
    assert.throws(native.run, /lost focus/);
    assert.deepEqual(native.state.submissions, []);
});
test('does not report success when ChatGPT leaves the prompt unsent', () => {
    const native = host({ rejectSubmit: true });
    assert.throws(native.run, /submission was not confirmed/);
    assert.deepEqual(native.state.submissions, ['what is regression']);
});
