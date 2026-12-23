# Ferrum shell integration for fish (FR-SESS-005): OSC 7 reports the working directory and
# OSC 133 marks prompt (A), input (B), output (C) and the exit status (D). Ferrum loads this file
# with `--init-command`, after the user's configuration, and never edits it.

function __ferrum_prompt --on-event fish_prompt
    printf '\e]7;file://%s%s\a' (prompt_hostname) (string escape --style=url -- $PWD)
    # `fish_prompt` was replaced since the last prompt: the mark is not in it any more.
    set -q __ferrum_is_marked; or printf '\e]133;A\a'
    set -e __ferrum_is_marked
end

function __ferrum_preexec --on-event fish_preexec
    printf '\e]133;C\a'
end

function __ferrum_postexec --on-event fish_postexec
    printf '\e]133;D;%s\a' $status
end

# Marks the prompt (A) and its end (B) around the user's prompt function, whichever it is: fish
# calls it alone to draw the prompt again (Ctrl+L).
set -g __ferrum_is_marked
if functions -q fish_prompt
    functions --copy fish_prompt __ferrum_user_prompt
    function __ferrum_status
        return $argv[1]
    end
    function fish_prompt
        set -l last $status
        set -g __ferrum_is_marked
        printf '\e]133;A\a'
        __ferrum_status $last
        __ferrum_user_prompt
        printf '\e]133;B\a'
    end
end
