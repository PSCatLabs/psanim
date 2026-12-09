#!/bin/zsh -f
# psanim's Claude Code hook for the agent visualizer (#177): appends one
# JSON line per agent event to a local file, which the macOS host's
# `file` feed tails (hosts/macos/README.md, "The agent visualizer").
#
# Claude Code runs it on PreToolUse (matcher Agent), SubagentStart,
# SubagentStop and SessionEnd, with the event's JSON on standard input
# (https://code.claude.com/docs/en/hooks). settings-example.json installs it.
#
# Written line by event, with `t` the wall-clock time in seconds:
#   PreToolUse     {"t":..,"event":"PreToolUse","session":..,"type":..,"desc":..,"parent":..}
#                  an Agent tool call about to launch a subagent: its
#                  subagent_type and short description (at most 80
#                  characters, cut ones ending in ...); `parent` is the calling agent, when a
#                  subagent launches one
#   SubagentStart  {"t":..,"event":"SubagentStart","session":..,"agent":..,"type":..}
#   SubagentStop   {"t":..,"event":"SubagentStop","session":..,"agent":..,"type":..}
#   SessionEnd     {"t":..,"event":"SessionEnd","session":..,"reason":..}
# Nothing else from the payload is kept: no prompt, no answer, no paths.
#
# The file is $PSANIM_AGENTS_FILE, else ~/.local/state/psanim/agents.jsonl.
# Past 4 MB it is renamed to agents.jsonl.1 (one old file kept), under a
# lock on agents.jsonl.lock.
#
# Fast and harmless: zsh builtins only (no process started), each line
# written with one append, and it always exits 0, so it can never block or
# fail the agent. `-f` skips the user's zsh startup files.
{
  zmodload zsh/datetime zsh/files zsh/stat zsh/regex zsh/system
  export LC_ALL=en_US.UTF-8
  # All of standard input, in 64 KB reads (`read -d ''` goes a byte at a
  # time: a second for a 3 MB payload). The whole payload is searched, since
  # JSON keeps no order: a long answer may come before the agent's id.
  payload=''
  while sysread -s 65536 chunk; do payload+=$chunk; done

  # field NAME: the JSON string value of the first unescaped "NAME": key,
  # as it is written (still JSON-escaped), in REPLY; empty if none. A key
  # inside a string value is escaped (\"NAME\") and cannot match.
  field() {
    local pat='"'$1'"[[:space:]]*:[[:space:]]*"(([^"\\]|\\.)*)"'
    if [[ $payload =~ $pat ]]; then REPLY=$match[1]; else REPLY=''; fi
  }

  field hook_event_name; event=$REPLY
  case $event in
    PreToolUse|SubagentStart|SubagentStop|SessionEnd) ;;
    *) exit 0 ;;
  esac
  field session_id; session=$REPLY
  printf -v now '%.3f' $EPOCHREALTIME
  line='{"t":'$now',"event":"'$event'","session":"'$session'"'
  case $event in
    PreToolUse)
      field tool_name
      [[ $REPLY == Agent ]] || exit 0
      field subagent_type; line+=',"type":"'$REPLY'"'
      field description; desc=$REPLY
      if (( ${#desc} > 80 )); then
        # Cut after whole escapes only (\", \\, \u00e9, a surrogate pair
        # \ud83d\ude00), at 77 characters of text and ... after them.
        local -i i=1 n=0 k
        while (( i <= ${#desc} && n < 77 )); do
          if [[ ${desc[i]} == '\' ]]; then
            if [[ ${desc[i+1]} == u ]]; then
              k=6
              [[ ${(L)desc[i+2,i+3]} == d[89ab] && ${(L)desc[i+6,i+9]} == '\ud'[c-f] ]] && k=12
            else
              k=2
            fi
          else
            k=1
          fi
          (( i += k, n += 1 ))
        done
        (( i <= ${#desc} )) && desc=${desc[1,i-1]}'...'
      fi
      line+=',"desc":"'$desc'"'
      field agent_id; [[ -n $REPLY ]] && line+=',"parent":"'$REPLY'"'
      ;;
    SubagentStart|SubagentStop)
      field agent_id; line+=',"agent":"'$REPLY'"'
      field agent_type; line+=',"type":"'$REPLY'"'
      ;;
    SessionEnd)
      field reason; line+=',"reason":"'$REPLY'"'
      ;;
  esac
  line+='}'

  file=${PSANIM_AGENTS_FILE:-$HOME/.local/state/psanim/agents.jsonl}
  [[ -d ${file:h} ]] || mkdir -p ${file:h}
  # The rotation and the append under one lock (file.lock, made if
  # missing), so two hooks at the threshold cannot both rename: the second
  # would replace the first's .1 before the feed has read it. A lock not
  # had within a second still appends, without rotating.
  : >> $file.lock
  if zsystem flock -t 1 -f lockfd $file.lock; then
    if [[ -f $file ]] && zstat -A size +size $file && (( size[1] > 4194304 )); then
      mv -f $file $file.1
    fi
  fi
  print -r -- $line >> $file
} 2>/dev/null
exit 0
