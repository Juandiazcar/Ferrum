# Ferrum shell integration for zsh (FR-SESS-005): OSC 7 reports the working directory and OSC 133
# marks prompt (A), input (B), output (C) and the exit status (D). Ferrum points ZDOTDIR at this
# file's directory only so that zsh reads it first. It restores the user's ZDOTDIR at once, so
# every other startup file, system and user, runs exactly as without Ferrum (history, for one,
# stays in the user's HISTFILE), then loads the user's .zshenv. It never edits the user's files.

if [[ -n ${FERRUM_USER_ZDOTDIR+x} ]]; then
    ZDOTDIR=$FERRUM_USER_ZDOTDIR
    unset FERRUM_USER_ZDOTDIR
else
    unset ZDOTDIR
fi
[[ -r ${ZDOTDIR:-$HOME}/.zshenv ]] && source "${ZDOTDIR:-$HOME}/.zshenv"

if [[ -o interactive ]]; then
    # Percent-encodes every byte outside the URL-safe set (LC_ALL=C makes each byte a character).
    __ferrum_osc7() {
        emulate -L zsh
        setopt extended_glob
        local LC_ALL=C
        print -rn -- $'\e]7;file://'"${HOST}${PWD//(#m)[^A-Za-z0-9\/._~-]/%${(l:2::0:)$(( [##16] #MATCH ))}}"$'\a'
    }

    # Set while a command runs: an empty line is none.
    __ferrum_ran=""

    # The marks are printed around the prompt, never put in it: a theme may set PS1 after every
    # hook of ours (powerlevel10k does), and its options decide what PS1 may hold.
    __ferrum_precmd() {
        local exit_status=$?
        if [[ -n $__ferrum_ran ]]; then
            print -rn -- $'\e]133;D;'"${exit_status}"$'\a'
        fi
        __ferrum_ran=""
        __ferrum_osc7
        print -rn -- $'\e]133;A\a'
    }

    # The line editor starts: the prompt is on the screen.
    __ferrum_line_init() {
        print -rn -- $'\e]133;B\a'
    }

    # Clearing the screen takes the mark with it, and the line editor draws the prompt again
    # without the hooks. `zle -R` draws it now: the clear waits in a buffer that a mark printed
    # before would overtake. Then the mark goes to the top of the screen, where the prompt starts.
    __ferrum_mark_top() {
        zle -R
        print -rn -- $'\e7\e[H\e]133;A\a\e8'
    }
    __ferrum_clear_screen() {
        zle __ferrum_user_clear_screen -- "$@" || :
        __ferrum_mark_top
    }
    __ferrum_clear_key() {
        zle __ferrum_user_clear_key -- "$@" || :
        __ferrum_mark_top
    }

    __ferrum_wrap_clear() {
        # A widget of the user on Ctrl+L that clears the screen in its own way.
        local key=${$(bindkey '^L')[(w)2]}
        if [[ $key != clear-screen && ${functions[${widgets[$key]#user:}]} == *clear* ]]; then
            zle -A -- $key __ferrum_user_clear_key
            zle -N -- $key __ferrum_clear_key
        fi
        zle -A clear-screen __ferrum_user_clear_screen
        zle -N clear-screen __ferrum_clear_screen
    }

    __ferrum_preexec() {
        __ferrum_ran=1
        print -rn -- $'\e]133;C\a'
    }

    # Installed at the first prompt, after the user's startup files added their own hooks and
    # widgets, which stay: the command's end is reported before what the hooks print. Zsh gives
    # every hook the status of the last command.
    __ferrum_install() {
        emulate -L zsh
        precmd_functions=(__ferrum_precmd "${(@)precmd_functions:#__ferrum_install}")
        preexec_functions+=(__ferrum_preexec)
        if [[ -o zle ]] && autoload -Uz add-zle-hook-widget; then
            add-zle-hook-widget line-init __ferrum_line_init
            __ferrum_wrap_clear
        fi
        unfunction __ferrum_install __ferrum_wrap_clear
        __ferrum_precmd
    }
    precmd_functions+=(__ferrum_install)
fi
