on run argv
    set expressionText to item 1 of argv
    tell application "System Events"
        if not UI elements enabled then error "Accessibility permission is required"
    end tell
    tell application id "com.apple.calculator" to activate
    tell application "System Events"
        repeat 100 times
            if exists process "Calculator" then
                tell process "Calculator"
                    if frontmost and (count of windows) > 0 then exit repeat
                end tell
            end if
            delay 0.05
        end repeat
        tell process "Calculator"
            if not frontmost or (count of windows) = 0 then error "Calculator did not become ready"
            -- Scientific mode accepts parentheses and powers. Escape clears the
            -- current calculation before typing, so repeated handoffs replace it.
            keystroke "2" using command down
            delay 0.15
            if not frontmost then error "Calculator lost focus before input"
            key code 53
            keystroke expressionText
            keystroke "="
        end tell
    end tell
end run
