#!/bin/bash
# Installs the last build on the booted simulator and launches it (STACK=1: the last one made with
# that, scripts/build.sh). LINK_CODE=<code> hands it a
# link code, as if entered, so a test can link it with a Mac (`codealong devices code` there),
# QUERY=<text> types it into the quick search (the keyboard up, as while you write; SUGGEST=bot:<slug> or
# send:<key> then takes that one of the suggestions for it, as a tap on it does, and with QUERY='@<slug> …' the
# former hands it to that bot), and OPEN=<key> opens that session
# (`@<Mac short id>:<key there>`) once its Mac lists it, as a `codealong://session/` link does
# without the system asking first. OPEN=queue, sessions, prs, bots or todos
# opens that page of the list, which otherwise is the one it was last on. OPEN=queue:<key> opens a
# session as a tap on its row in Queue does, which goes on by itself once it's settled.
# OPEN=pr:<owner/name#number> opens a PR's page, OPEN=bot:<slug> a bot's page (by its slug, id or name, once a Mac that shares its bots lists it), OPEN=macs the Macs sheet, OPEN=talk talks with the queue (a real one, as PRESS=call below, with CALL_SAYS in place of the microphone) and OPEN=talk:shown (or talk:aside, its page put away) shows one partway with nobody on the line, and OPEN=macs:<short> a Mac's accounts there. LOOK_ONLY=1 marks nothing it goes on from seen or done, for a check that goes
# through your real sessions and must leave them as they were, QUEUE=<key>,<key> is what it
# goes through in place of what waits on you, IMPROVE=1 presses Improve Codealong a few
# seconds in, once the Macs have answered, SIDE='/side [question]' types that into the box of
# the session OPEN opens and sends it, opening its side conversations, and PRESS=raise|remove|edit
# presses Move to top (or Back in line) there, or Remove or Edit beside the first message it holds,
# PRESS=loud its Loud, on or off, PRESS=urgent its Urgent, which clears it, PRESS=archive its Archive (for what a check started),
# (PRESS=sendnow its Send now);
# PRESS=send:<words> sends those to it, as the box does, PRESS=type:<words> writes them in its box
# and presses Send (a command led by `!` runs on its Mac), PRESS=tryagain presses Try again beside an
# API error that ended its last turn, PRESS=carryon presses Carry on beside a usage limit that
# stopped it once the limit has lifted, PRESS=questions opens the questions card below, as a tap
# on its folded head does, PRESS=raised opens the comment of the agent that moved it to the top,
# PRESS=hidecomment presses × on it, and PRESS=showcomment shows it again,
# PRESS=tasks opens the list of what
# its agent left running in the background with the first one's output shown, PRESS=terminal
# opens its terminals' sheet on the one it waits on, PRESS=taskstop
# presses Stop on the first of those still running, PRESS=pr presses Open PR in its menu,
# PRESS=details brings its details down from its title (a PR's too, with OPEN=pr:), PRESS=asked:<acts>
# acts on what a PR OPEN=pr: opens asks you, acts split by `;`: pick:<label>, fold or see (the reviewer's
# while a bot has them), never posting any,
# PRESS=label:<name> puts that
# label on it, or takes it off where it wears it, PRESS=link:<url> opens that link as a tap on
# it in the conversation does (a `codealong://session/…` one, named as that session's Mac names
# its sessions), PRESS=box opens its reply box as a tap on it does, and PRESS=mode:<id> picks
# that mode (`acceptEdits`, say) in the menu beside Send (or has one that isn't running go on in it), PRESS=acceptall:on and PRESS=acceptall:off
# turn Accept all on or off there, and PRESS=acceptall presses it on the card of the call it waits on; PRESS=turn opens the newest finished turn's
# "Worked for …" line, as a tap on it does; PRESS=steps opens the newest run of calls in it and the
# first of them; PRESS=output opens the newest call whose output its Mac
# cut, with the turn and run it's in, so its whole is read, or reads the whole under a command you
# ran; PRESS=autosnooze presses Auto snooze, first in its Snooze
# menu; PRESS=useheld presses Use as answer, and PRESS=discardheld Discard, on the first message
# Codealong holds for it while it waits on you; PRESS=allow and PRESS=deny press Allow (Deliver,
# Resume & send, Move) or Deny on the card of what it waits on; PRESS=pin presses Pin or Unpin in its
# menu, PRESS=listen the microphone in its box, or a kind in its menu (PRESS=listen:notes, coach,
# requests or custom:<words>), hearing HEARD's words in turn, PRESS=call (PRESS=call:list goes back to the list then) Talk in it (a real one, on that Mac's account with a voice), saying the
# recording CALL_SAYS=<wav, 48 kHz> in place of the microphone and playing nothing, PRESS=doneafter Done after this turn or Cancel done after turn there, PRESS=fork its Fork, PRESS=fork:reply|prompt|first Fork from
# here on the newest reply or prompt of yours that has it, or the first message, and PRESS=startedby its Started by, which opens the bot that started it;
# PRESS=files opens Files in its menu, PRESS=files:<name> the file or folder so named there and
# PRESS=files:<folder>/<name> one in a folder of it, PRESS=files:<folder>?<words> the folder with
# those in its filter, PRESS=opens:<path> the file its replies name so, as a tap on it there does (`:42` after it for a line),
# PRESS=rename its Rename…, and PRESS=rename:<name>
# names it that; PRESS=botanswer:<words>|<words> answers the ask its bot shows over its box, each question
# with its words in turn, PRESS=botdismiss dismisses it, PRESS=botask:<n> brings up the nth of those its
# bot has open there, and PRESS=botfold folds them to a line. PRESS=side:<acts> acts in the side conversations SIDE opens, once it has asked: acts split by
# `;`, each ask:<words> (asked as Ask does), now:<words> (Send now), steer, edit or remove (Send now,
# Edit or Remove beside the first queued question), stop, or wait:<seconds>. PRESS=bot:<acts> acts on the
# bot's page OPEN=bot: opens, once its conversation is read: acts split by `;`, each send:<words>
# (written to it as its box does), now:<words> (as its Send now does), stop (its session's turn), tasks
# (what its session left running listed, the first one's output shown), answer:<words>|<words> (the ask over its box answered, each
# question with its words in turn, as its buttons do), dismiss (that ask dismissed, as its Dismiss does),
# uncheck:<title> (that session of those it offers to archive kept open, or checked again), archive (those left checked archived),
# ask:<n> (the nth of its open asks brought up over the box), fold (them folded to a line),
# question:<n> (the nth question of the one over the box), pick:<label> (that choice of the question showing),
# earlier (the page before read), opens:<path> (the file it named so, as a tap on it does), rename (its Rename… opened), call (as PRESS=call), quiet or loud (on or off), fresh, pause or resume (as its menu's Start
# afresh or Wake now, and Pause or Resume its schedules), past (its closed asks' lines opened), updates (its lines of updates along a turn opened), or wait:<seconds>. NEW_WORKTREE=1 turns the start box's
# New worktree on, where the account and place picked (`start.account`, `start.place`) take one, and
# INCOGNITO=1 its Incognito.
set -euo pipefail
cd "$(dirname "$0")/.."
config=Debug
if [ "${STACK:-}" = 1 ]; then config=Release; fi
APP=DerivedData/Build/Products/$config-iphonesimulator/Codealong.app
# The ID the build has (project.yml's), not one written here again.
ID=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$APP/Info.plist")
xcrun simctl install booted "$APP"
SIMCTL_CHILD_CODEALONG_LINK_CODE="${LINK_CODE:-}" SIMCTL_CHILD_CODEALONG_QUERY="${QUERY:-}" SIMCTL_CHILD_CODEALONG_SUGGEST="${SUGGEST:-}" SIMCTL_CHILD_CODEALONG_OPEN="${OPEN:-}" SIMCTL_CHILD_CODEALONG_LOOK_ONLY="${LOOK_ONLY:-}" SIMCTL_CHILD_CODEALONG_QUEUE="${QUEUE:-}" SIMCTL_CHILD_CODEALONG_IMPROVE="${IMPROVE:-}" SIMCTL_CHILD_CODEALONG_SIDE="${SIDE:-}" SIMCTL_CHILD_CODEALONG_PRESS="${PRESS:-}" SIMCTL_CHILD_CODEALONG_NEW_WORKTREE="${NEW_WORKTREE:-}" SIMCTL_CHILD_CODEALONG_INCOGNITO="${INCOGNITO:-}" SIMCTL_CHILD_CODEALONG_HEARD="${HEARD:-}" SIMCTL_CHILD_CODEALONG_CALL_SAYS="${CALL_SAYS:-}" xcrun simctl launch --terminate-running-process booted "$ID"
