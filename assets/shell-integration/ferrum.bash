# Ferrum shell integration for bash (FR-SESS-005): OSC 7 reports the working directory and
# OSC 133 marks prompt (A), input (B), output (C, bash 4.4 and later) and the exit status (D).
# Ferrum starts bash with `--rcfile` pointing here, so this file loads the user's startup files
# itself, exactly as bash would, and never edits them.
#
# A DEBUG trap of the user runs before every simple command, so at a prompt Ferrum runs none: its
# work is expansions, in PS1, PS0 and a redirection. Expansions, braces and function definitions
# run no trap, and without `functrace` neither does a command substitution.

# Stands for `trap` while the user's files run, so that their DEBUG trap does not see this file:
# the real one evaluates `__ferrum_trap[__ferrum_own]`, their text at 0 and nothing at 1.
__ferrum_own=1
__ferrum_trap=()
__ferrum_debug='eval "${__ferrum_trap[__ferrum_own]-}"'
trap() {
    { __ferrum_none() { :; }; } 2>&$((__ferrum_own = 1, 2))
    local action=- name names=() is_debug="" status=0 quote="'"
    if [[ $# == 0 || $1 == -[lp]* ]]; then
        # What bash prints, with the user's text for ours. A function does not see the trap: it is
        # set again.
        [[ -z ${__ferrum_trap+x} ]] || builtin trap -- "$__ferrum_debug" DEBUG
        name=$(builtin trap "$@") || status=$?
        if [[ $name == *"$__ferrum_debug"* ]]; then
            printf %s "${name%%"$__ferrum_debug"*}" "${__ferrum_trap//$quote/$quote\\$quote$quote}"
            name=${name#*"$__ferrum_debug"}
        fi
        [[ -z $name ]] || printf '%s\n' "$name"
        return $((__ferrum_own = 0, status))
    fi
    [[ $1 == -- ]] && shift
    if (( $# > 1 )); then
        action=$1
        shift
    fi
    for name; do
        case "$name" in
            [Dd][Ee][Bb][Uu][Gg]) is_debug=1 ;;
            *) names+=("$name") ;;
        esac
    done
    if [[ -n ${names+x} || -z $is_debug ]]; then
        builtin trap -- "$action" ${names+"${names[@]}"} || status=$?
    fi
    if [[ -n $is_debug && $action == - ]]; then
        # Bash gives a function's caller its trap back: it stays, with nothing to run.
        unset "__ferrum_trap[0]"
    elif [[ -n $is_debug ]]; then
        __ferrum_trap=("$action")
        builtin trap -- "$__ferrum_debug" DEBUG
    fi
    return $((__ferrum_own = 0, status))
}

# Sources a startup file; what is added to its name is empty, and clears `__ferrum_own` once the
# trap ran for this command. The braces after it set the variable again.
__ferrum_file=/etc/bash.bashrc
if [ -n "${FERRUM_BASH_LOGIN-}" ]; then
    unset FERRUM_BASH_LOGIN
    if [ -r /etc/profile ]; then
        . /etc/profile${__ferrum_own:$((__ferrum_own = 0)):0}
        { __ferrum_none() { :; }; } 2>&$((__ferrum_own = 1, 2))
    fi
    for __ferrum_file in ~/.bash_profile ~/.bash_login ~/.profile; do
        [ -r "$__ferrum_file" ] && break
    done
else
    if [ -r /etc/bash.bashrc ]; then
        . /etc/bash.bashrc${__ferrum_own:$((__ferrum_own = 0)):0}
        { __ferrum_none() { :; }; } 2>&$((__ferrum_own = 1, 2))
    fi
    __ferrum_file=~/.bashrc
fi
if [ -r "$__ferrum_file" ]; then
    . "$__ferrum_file${__ferrum_own:$((__ferrum_own = 0)):0}"
    { __ferrum_none() { :; }; } 2>&$((__ferrum_own = 1, 2))
fi
unset __ferrum_file

# Percent-encodes every byte outside the URL-safe set, so any directory name is reported intact.
# Returns `$1`: the status is still the user's for the rest of a prompt.
__ferrum_osc7() {
    local LC_ALL=C path="" index char code
    for (( index = 0; index < ${#PWD}; index++ )); do
        char=${PWD:index:1}
        case "$char" in
            [a-zA-Z0-9/._~-]) path+="$char" ;;
            *)
                # bash 3.2 reports bytes above 127 as negative numbers: keep the low 8 bits.
                printf -v code '%d' "'$char"
                printf -v char '%%%02X' $(( code & 255 ))
                path+="$char"
                ;;
        esac
    done
    printf '\033]7;file://%s%s\007' "${HOSTNAME-}" "$path"
    return "${1:-0}"
}

# Tests in expansions alone: `${__ferrum_yes#"${text/*pattern*/$__ferrum_yes}"}` is empty when the
# pattern is in the text, else the name of the variable that is 1. `__ferrum_on[1]` is not empty.
__ferrum_yes=__ferrum_one
__ferrum_one=1
__ferrum_on=("" 1)
# With `functrace` a command substitution runs the DEBUG trap: `${-//[^T]/}` ends the name.
__ferrum_traced_=0
__ferrum_traced_T=1

# Whether a command ran since the last prompt. Bash 4.4 and later say when one starts (PS0);
# before, and when prompts do not expand variables, every line counts as a command.
__ferrum_ran=0
__ferrum_ran_next=1
__ferrum_ended=0

# What goes before the user's PS1. Without `promptvars` there is no status, and the directory is
# reported by `__ferrum_prompt`.
__ferrum_before='\[\033]133;A\007\]'
if shopt -q promptvars; then
    # The directory: as it is when it needs no escape (no process to start), else escaped; with
    # `functrace` only `%` is, and a name with control characters is not reported.
    __ferrum_plain='${__ferrum_yes#"${PWD/*[^abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789\/._~-]*/$__ferrum_yes}"}+0'
    __ferrum_clean='${__ferrum_yes#"${PWD/*[[:cntrl:]]*/$__ferrum_yes}"}+0'
    __ferrum_traced='__ferrum_traced_${-//[^T]/}'
    __ferrum_before='\[${__ferrum_on[__ferrum_ended = __ferrum_ran, __ferrum_ran = __ferrum_ran_next, __ferrum_ended]:+\033]133;D;$?\007}'
    __ferrum_before+='${__ferrum_on['"($__ferrum_plain) || $__ferrum_traced && ($__ferrum_clean)"']:+\033]7;file://${HOSTNAME-}${PWD//%/%25}\007}'
    __ferrum_before+='${__ferrum_on['"!($__ferrum_plain) && !$__ferrum_traced"']:+$(__ferrum_osc7 $?)}\033]133;A\007\]'
    unset __ferrum_plain __ferrum_clean __ferrum_traced
fi

# Puts the marks in PS1. B goes before the space most prompts end with: readline 8.3 (bash 5.3) draws
# a prompt with non-ASCII text twice when it ends in something invisible.
__ferrum_wrap() {
    case "$PS1" in
        *'133;B'*) ;;
        *[!\\]' ') PS1="$__ferrum_before${PS1% }"'\[\033]133;B\007\] ' ;;
        *) PS1="$__ferrum_before$PS1"'\[\033]133;B\007\]' ;;
    esac
}

# Runs after the user's hooks when PS1 has no marks: a theme may set it every time.
__ferrum_prompt() {
    __ferrum_wrap
    shopt -q promptvars || __ferrum_osc7
    # bash-preexec takes this command for the user's next one.
    if declare -F __bp_interactive_mode >/dev/null; then
        __bp_interactive_mode force
    fi
}

# In a command substitution, with the DEBUG trap: prints the descriptor that lets
# `__ferrum_prompt` run (0) or not. A trap of the user would see it, so then only the start of the
# prompt is marked. bash-preexec's own trap knows the hooks.
__ferrum_ask() {
    case "$1" in
        "" | *__bp_preexec_invoke_exec*) printf 0; return ;;
    esac
    printf 1023
    {
        __ferrum_osc7
        [[ $PS1 == *'133;A'* ]] || printf '\033]133;A\007'
    } >/dev/tty
}

# The last of the user's hooks, which see `$?`, PIPESTATUS and `$_` untouched. A redirection to a
# descriptor nobody opens (1023) skips the braces without a command. In a shell that inherits an
# exported PROMPT_COMMAND the variables are not set, and nothing runs. bash-preexec looks for the
# command on a line of its own.
__ferrum_hook='{
{ __ferrum_none() { :; }; } <&$(__ferrum_ask "$(trap -p DEBUG)") &&
__ferrum_prompt
} 2>/dev/null <&$(( ('"\${__ferrum_yes#\"\${PS1/*__ferrum_osc7*/\$__ferrum_yes}\"}"'+0) && !__ferrum_traced_${-//[^T]/} ? 0 : 1023 )) && { __ferrum_none() { :; }; }'
# Bash 5.1 and later run every element of a list; older ones the first (the plain string).
if (( BASH_VERSINFO[0] * 100 + BASH_VERSINFO[1] >= 501 )) &&
    [[ "$(declare -p PROMPT_COMMAND 2>/dev/null)" == "declare -a"* ]]; then
    PROMPT_COMMAND+=("$__ferrum_hook")
else
    PROMPT_COMMAND="${PROMPT_COMMAND:+$PROMPT_COMMAND
}$__ferrum_hook"
fi
unset __ferrum_hook

if (( BASH_VERSINFO[0] * 100 + BASH_VERSINFO[1] >= 404 )); then
    PS0="${PS0-}"'\033]133;C\007'
    if shopt -q promptvars; then
        # The arithmetic runs in this shell, and the expansion around it is empty.
        PS0+='${__ferrum_ran:$((__ferrum_ran = 1, 0)):0}'
        __ferrum_ran_next=0
    fi
fi
__ferrum_wrap

# The user's trap as they wrote it: nothing may come after it.
unset -f trap
if [[ -n ${__ferrum_trap+x} ]]; then
    unset __ferrum_debug
    trap -- "$__ferrum_trap" DEBUG
elif [[ "$(trap -p DEBUG)" == *"$__ferrum_debug"* ]]; then
    trap - DEBUG
    unset __ferrum_debug
fi
