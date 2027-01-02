# Codealong for iPhone

A native iOS app (SwiftUI over a Rust core) for the sessions on all of a person's Macs running
Codealong ([codealong/codealong](https://github.com/codealong/codealong), the main repo). README.md
says what it is and how it fits; the plan is the main repo's `design/plans/ios.md`.

Like the Mac app, it's meant for other people too: nothing may assume the user's own Macs,
projects or naming.

## Commands

```bash
scripts/build-core.sh          # Rust core → build/CodealongCore.xcframework + Codealong/Generated (SIM_ONLY=1: simulator only)
swift scripts/make-sounds.swift  # the app's sounds → Codealong/Sounds (made from sine waves; checked in)
scripts/build.sh               # core if core/ changed since it was built (CORE=1 forces it), xcodegen, then the app, its extensions and Watch targets (when watchOS is installed) for the simulator
scripts/run.sh                 # install and launch on the booted simulator; LINK_CODE=<code> links it at launch
scripts/install-device.sh      # a release build on a paired iPhone or iPad, signed by your team (README, Get it on your iPhone); DRY_RUN=1 says what it would use
(cd core && cargo test)        # the core's tests
scripts/check-sound.sh         # what a call's sound goes through (Codealong/CallPipes.swift), run on this Mac
scripts/check-push.sh          # that what a Mac seals for a notification opens here (Shared/PushNotice.swift), run on this Mac
```

Rust builds go to `../codealong-ios-target` (`.cargo/config.toml`), shared by every worktree: cargo
rebuilds the core when another worktree built it last, and build-core.sh runs take turns. Don't
build in a target directory of your own (`CARGO_TARGET_DIR`) or a clone of the shared one: each
costs gigabytes and nothing cleans it up while your session lives.
`Codealong.xcodeproj`, each target's `Info.plist` and the entitlements files are generated from
`project.yml` (with `push.yml` and `watch.yml`) by XcodeGen (`scripts/xcodeproj.sh`): change the spec, never a pbxproj. The Watch app's targets are in
`watch.yml`, added where this Xcode has watchOS (`WATCH=0` leaves them out), and to a phone's build
only with `WATCH=1`: a build with them fails where the team's profiles don't have the Watch. What
notifications need, their entitlement and extension, is in `push.yml`, left out with `PUSH=0`, as
install-device.sh does for a free Personal Team, whose builds fail with them.

## The main repo is the source of the protocol

Everything the phone and the Macs say to each other is in the main repo's crate `codealong-peer`
(`src-tauri/peer/`), with its plain data in `codealong-peer-types` (`src-tauri/peer/types/`,
re-exported by `codealong-peer`): the messages and key proofs (`proto`), link codes and iroh
(`net`), feeds (`feed`), the worktree, session and API data (`model`, `api`), and the watching
client (`client`). `core/`
here is only a UniFFI layer over that client plus what the phone shows (rows, sorted as the
Mac's board sorts them). So:

- A change to what goes between devices is made in the main repo first, landed there (its
  CLAUDE.md), then picked up here by moving the pin.
- `core/Cargo.toml` depends on `codealong-peer` by git, pinned to a commit in `origin/main`:
  never a path into the main checkout, where other sessions' uncommitted edits sit. To work on
  both at once, point it at a worktree of your own with a cargo `[patch]` and don't commit that.
- The phone has to work with Macs on older and newer builds: a message a peer doesn't know ends
  the connection there, so only send new messages to Macs that say they know them.

To take a newer one: set `rev` in `core/Cargo.toml` to a commit in the main repo's `origin/main`,
then `scripts/build-core.sh` (cargo fetches it with git; build.sh and install-device.sh rebuild
the core whenever `core/` isn't what it was last built from).

## How the phone is a device

- It has an Ed25519 device key in the Keychain (this device only), which belongs to the app's ID:
  `dev.codealong.app` for Codealong's own team and `dev.codealong.app.<team ID>` for anyone else's
  (install-device.sh), so a build with another ID is another app, linked anew. It links with a
  Mac's link code (`cal1…`: the Mac's key and a one-time secret) over iroh, typed or pasted, or as the
  `codealong://link/<code>` its QR code holds, which the camera opens here (the app asks first).
  Its hello says it's a phone (or a tablet), so the Mac lists it apart in Settings › Devices,
  sends it its feed, answers its requests, and never dials it or asks it to search.
- It never sends a feed, and answers every request with a refusal but two: `ear-start` and
  `ear-stop`, by which a Mac has it hear for a listening you asked for here.
- It reads with `session-page`, `session-newer`, `session-pending`, `session-way`,
  `session-stream`, `session-watch`, `start-options`, `route`, `search`, `session-task-output`, `session-tool-output`, `shell-commands`,
  `call-plan`, `call-now` (how a call stands, asked all along it), `call-end`,
  `side-get`, `side-past`, `session-terminals`, `terminal-watch` (its screen then comes as `terminal`
  messages, from a Mac whose hello says `terminals`), `pr-detail`, `pr-merge-box`, `image-read`, `session-sent-file`, `session-files`,
  `session-file-stat`, `session-folder-list` and `session-folder-tree` (what a session showed you and
  what's in its folders, core/src/files.rs, asked only of a Mac of 0.60 or later, and all that's under
  a folder, for its filter, only of one that says `folder-tree-1`; and which of the files its replies
  name are there, core/src/named.rs, a bot's by when it said them, `api::BOT_SAID`, only of a Mac of
  0.62 or later), `bot-conversation`, `todo-list` and `archived-sessions`
  (core/src/archive.rs, whose query and answer mirror the main repo's archived.rs until
  `codealong-peer` carries them; asked only of a Mac that keeps archived sessions off the phone's
  feed, which it does only for a phone whose hello says `archived`, and the client's
  `watcher_knows` has left that out since fa4fbbf1), says where it takes notifications (`notify-me`,
  core/src/notices.rs, only to a Mac that says `phone-notices-1`), and organizes
  (`mark-seen`, `mark-unread`, `session-archive`, `session-rename`, `session-raise`,
  `session-urgent` (only to clear it), `session-loud` (only a Mac that says `heard-1`), `session-pin`, `session-snooze`, `session-quiet`, `session-label`, `session-suggest`,
  `pr-snooze`, `pr-questions-away` (only a Mac that says `phone-asks-1`)) with any Mac. It can only act (`call-start`, `session-send`, `session-answer`,
  `session-cancel`, `session-steer`, `session-unqueue`, `session-discard-held`, `session-use-held`, `session-task-stop`, `session-run-command`, `session-listen`, `session-resume`,
  `session-model`, `session-effort`, `session-mode`, `session-accept-all`, `session-fork`, `session-edit`,
  `session-done`, `session-done-after`, `start`, `side-ask`, `side-stop`, `side-steer`, `side-unqueue`, `side-close`, `side-forget`, `bot-send`, `bot-answer`, `bot-pause`, `bot-fresh`, `bot-dismiss`, `bot-ask-archive` and `pr-answer` (only a Mac that says `phone-asks-1`), `bot-ask-merge` (only one that says `phone-merges-1`), `pr-review`, `pr-merge`,
  `image-keep`, `file-keep` (Macs since 0.69), `todo-change`, `terminal-input`, `terminal-open`, `terminal-resize`, `terminal-close`, `account-sign-in` with its `-code`, `-state` and `-cancel`) where the Mac has remote control on (Settings › Devices there), and each of those is written
  to that Mac's `devices.log`. A field an older Mac would pass over without a word is sent only to one that
  knows it: a start kept apart from your others (`StartSpec::incognito`) is refused here for a Mac before 0.68
  (`not_apart`), which would start it as any other, and the mode a stopped session goes on in
  (`ResumeIn::mode`) is offered by, and sent to, one from 0.70 alone (core/src/resume_mode.rs). Who may ask for what is the main repo's `api::REQUESTS`; a Mac of an older
  build refuses a request it doesn't know, and the phone says why.
- A session listens through it (`session-listen`, an action): the phone asks its Mac, the Mac asks
  the phone back for its ear, and what the phone hears goes to that Mac as words (`Msg::Ears`), as
  another Mac's ear does (the main repo's farear.rs). The phone does only the microphone and the
  speech recognition (`PhoneEar.swift`); the transcript, the notes and what the agent is told are
  the Mac's. Asked only of a Mac whose hello says `phone-ears-1`. `CODEALONG_HEARD="one|two"` has a
  debug build hear those words, since the simulator has no speech model.
- A Mac takes what the phone sends as yours, as it takes what you type in its windows (a phone
  runs no agents): a message to a session that skips permission prompts claims that, so Claude
  Code doesn't hold it for you to allow (the main repo's actions.rs `From::Phone`).
- It's connected while the app is open and for 20 seconds after it goes to the background
  (`Store.leave`, on time iOS gives for it), for as long as a session listens through it or you're
  talking, and for 20 seconds again when Refresh is pressed on the Live
  Activity, on the phone or the Watch (`RefreshGlance`, which iOS runs in the app without opening it:
  `Store.refreshBehind`), or when the Watch app asks (`Store.reachBehind`, staying up while a Watch
  send is on its way). It shows the last feeds it saved until the Macs answer.
- A Mac tells it by itself when a session asks you something, with the app closed too: it sends
  through Apple's push service under the person's own push key (the main repo's phonepush.rs), to where
  the phone said as it connected (`Codealong/PhoneNotices.swift`: this app's token, its ID, its team,
  and whether the token is for Apple's sandbox servers, as an Xcode build's is). What it says is sealed
  with a key made here for that Mac (`Shared/NoticeKeys.swift`, in an App Group of its own) and opened
  by the extension in `Notify/`, which has no core: `Shared/PushNotice.swift` is the one place Swift
  reads JSON a Mac wrote, since the core would add some 20 MB. Unopened, it says only that a session
  asks something. Pages don't come this way (asked 2026-12-27): they're Bark's and Pushover's.
- What's in Queue and in what order is a Mac's `[queue]`, which its feed says (`DeviceInfo::queue`,
  with the todos that are due; a PR's card says when it's yours to merge): each Mac's own for what's
  on it (`Waits::waits_on`), and the first linked that says for the order (`queue::queue_order`, the
  one place that picks a Mac's settings for the whole list).
- The lock screen's Live Activity and the widgets (`Widgets/`, kept up by `LiveStatus`) show what
  the core's `glance` sums up: Queue's own count, order and headings (which the Live Activity draws
  as a line, `Widgets/QueueLine.swift`), so a change to what Queue lists goes there too. The Live
  Activity is there only while the core's `SessionsGlance.wanted` says so, unless the Macs sheet has
  it always or never (`LiveStatus.Shows`). The
  extension has no core and no network: `Shared/QueueGlance.swift` is all it's handed (within the
  4 KB iOS takes for the Live Activity), and the emblems' pictures, which the app leaves in the
  folder of the App Group (`Shared/GlancePictures.swift`). iOS cuts the lock screen's card off past
  160 points. The Watch and CarPlay draw the same line smaller (`LineSize.wrist`). To see it on a
  Watch, pair a simulated one with a simulated phone (`simctl pair`) and swipe up on its face: the
  card takes a minute to come the first time. The same extension holds the listening Live Activity
  (`Widgets/ListeningActivity.swift`, `Shared/ListeningAttributes.swift`, `StopListening`) and the
  Control Center and Action button controls (`Widgets/QueueWidget.swift`, `Shared/OpenQueue.swift`).
- The share sheet (`Share/`) connects to the Macs by itself, as this phone: a core of its own over
  copies of the app's links and feeds (`Shared/ShareKit.swift`) and the device key, in an App Group
  the widgets aren't in (`Shared/AppGroup.swift`). A Mac keeps one connection from a phone, the
  newest, so the app lets go of its own while the share sheet has one (`Store.lend`). It goes by the
  dated claim the share sheet keeps in that App Group (`ShareKit.isClaimed`), never by the order of
  what they tell each other: suspended, the app hears it all at once and in any order. What it sends
  is words, never a command (`plain_message`).
- Talk (`Calling`, `CallSound`, the core's `calls.rs` and `line.rs`; “call” in code, “Talk” to people)
  is with a session, a bot or the queue. With the queue it's on the first linked Mac that can
  (`Core::talk_with_queue`), which has the queue, what was said and what's done; the phone shows where
  it is (`TalkView`), and the time left to stop an act, which goes by that Mac's clock
  (`CallStands::now`). It took the place of going hands-free by the phone's own voice (2026-12-27):
  no other mode is kept beside it. `spoken.rs` is what the Watch reads out.
- What the lock screen shows is good for 90 seconds and told again while a Mac is connected
  (`LiveStatus.standsFor`), so iOS says "As of" by itself when it ends the app.
- iOS can start the app in the background (a Focus with its filter, `QueueFocus`), before the phone
  is first unlocked too: nothing made then may take what it can't read for what isn't there
  (`DeviceKey.loadOrCreate`).
- The Watch app (`Watch/`, with `WatchWidgets/` for watch faces, Control Center and the Action
  button, both in `watch.yml`) has no core and reaches no Mac: watchOS keeps apps off the connections
  iroh makes. It asks the iPhone app over WatchConnectivity (`WristAsk`, `WristDesk`), which iOS
  runs behind for each ask, and that connects as Refresh does (`Store.reachBehind`). It takes your
  words with watchOS's own dictation, since the speech framework isn't there.
- Each extension's ID is the app's with a word after it, and the App Groups are `group.` and the
  app's, all from `CODEALONG_ID` (project.yml).

## Checking changes

- `scripts/build.sh && scripts/run.sh`, then look at it in the simulator: the iOS Simulator
  tool's `screenshot` does it without the panel. Check light and dark.
- A change to how a page is drawn is run once with `STACK=1` too (`STACK=1 scripts/build.sh &&
  STACK=1 scripts/run.sh`), which has a phone's 1 MB of stack: the simulator otherwise has 8 MB, and
  a page that takes too much to draw crashes only on a phone. Swipe on from a session and snooze one
  from the caret in its box. A big part of a page goes in an `Apart`, and reads `row` once.
- `OPEN=talk CALL_SAYS=<wav, 48 kHz> scripts/run.sh` talks with the queue, that recording in place of the
  microphone and the voice unheard. It's a real one, on the Mac's account with a voice, and does what it's
  told to what really waits.
- The Watch app runs in a simulated Watch paired with the iPhone's simulator (`xcrun simctl pair`),
  its build being in the app's `Watch/`: install each on its own. `CODEALONG_OPEN`,
  `CODEALONG_PRESS` and `CODEALONG_HEARD` drive it (Watch/Wrist.swift `Check`). Where the iPhone
  says "counterpart app not installed", its simulator runs without `appconduitd`: `launchctl enable`
  and `bootstrap` it in `user/foreground` from the runtime's `NanoLaunchDaemons`.
- `xcrun simctl push <device> dev.codealong.app <file>` shows a notification and what a tap does (give
  it a `link` beside `aps`), but iOS doesn't hand it to the extension. A simulator has a token of its
  own, so a Mac with a push key reaches it as it does a phone.
- Real sessions are fine to test with, actions included: sending prompts, answering approvals,
  archiving. Linking the simulator with this Mac is fine too (unlink it after with `codealong
  devices unlink`).

## Conventions

- SwiftUI and Observation, Swift 6; no third-party Swift packages.
- Swift never parses JSON or re-derives a rule: the core hands it records, and what a session
  says was written by its Mac.
- UI copy is sentence case and plain words. Comments explain why, in plain sentences.

## Landing work

Commit with a descriptive message, have a change to code reviewed (*Review before pushing*),
`git fetch`, rebase onto `origin/main`, and `git push origin HEAD:main`. Ask before anything
destructive: force-push, reset, rebasing pushed commits, deleting branches.

The history was rewritten on 2026-10-17, before the repo went public (the main repo's was too, so
the codealong-peer pin moved with it), and the old `main` is kept here as `refs/pre-rewrite/main`.
A branch made before then shares no commits with `origin/main`: move your own commits with `git
rebase --onto origin/main $(git merge-base HEAD refs/pre-rewrite/main)`, never a plain `git rebase
origin/main` or `git pull`, which would replay the whole old history.

Open the last message of every turn that changed something with the work's status on one short
line (`Pushed: …`, `Committed: …`, `Not committed: …`), as the main repo's CLAUDE.md describes.

## Review before pushing

A change to code is reviewed by an agent of another provider before it's pushed, so a model
other than the one that wrote it reads it; a change only to docs, comments or these notes needs
none. The main repo does the same. These notes are your user's say-so for the helper it starts:
don't ask.

1. Once it's committed and its checks pass, start a helper in your checkout (the codealong
   skill's *Helpers*) on a signed-in account (`codealong accounts`) whose models come from
   another provider than yours: Codex when you're a Claude model, whatever your harness runs it
   (Antigravity, Cursor and OpenCode can), and Claude Code when you're any other. With none,
   another model than yours (`--model`).

   ```bash
   codealong start --helper --account <account> --prompt "Review the commits on this branch \
   that origin/main doesn't have (git log origin/main..HEAD, git diff origin/main...HEAD). \
   They <what they're for, in a sentence or two>. CLAUDE.md has the repo's rules. Look for \
   bugs, regressions, cases nothing handles, missing tests and breaks of CLAUDE.md, reading \
   whatever code you need. Change nothing: no edits, and no git command that writes. Answer \
   with each finding as file:line, how sure you are and why, the most serious first, or say \
   in a sentence that there's nothing to raise."
   ```

2. Wait for its reply. In Claude Code, run `codealong session wait <key> --timeout 1h` in the
   background; elsewhere, start the helper with `--report` too and end your turn until
   Codealong tells you it's done. When it waits on your user instead, tell them, and wait on
   with `--until-done`.
3. Weigh each finding against the code yourself: it's a teammate's view, not your user's word.
   Fix what holds up without asking, with a test where one would have caught it, and rerun the
   checks the fix touches; leave what doesn't. A finding that would change what your user asked
   for goes to them rather than into the code. When the fixes are more than small, ask it to
   look again (`session send`, then `session wait --since`). Then `codealong session done
   <key>`.
4. Under the status line, your last message says who reviewed it (account and model), what it
   raised, and what you did with each finding: fixed, or left and why. When no review could be
   had (the helper failed on every account you tried), push without one and say why there.
