<p align="center">
  <img src="design/app-icon.png" alt="" width="112" height="112" />
</p>

<h1 align="center">Codealong for iPhone</h1>

<p align="center"><strong>Your coding agents, in your pocket.</strong></p>

<p align="center">
  Every agent session on all your Macs, most urgent first, on your iPhone.<br />
  Read what they're doing, answer what they ask, and start new work, from anywhere.
</p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MITNC--1.0-red.svg" alt="MIT + NO CLAUDE License (MITNC-1.0)" /></a>
</p>

<p align="center">
  <a href="#what-you-can-do">What you can do</a>
  &nbsp;·&nbsp; <a href="#get-it-on-your-iphone">Get it on your iPhone</a>
  &nbsp;·&nbsp; <a href="#privacy-and-security">Privacy</a>
  &nbsp;·&nbsp; <a href="#faq">FAQ</a>
  &nbsp;·&nbsp; <a href="https://github.com/codealong/codealong">The Mac app</a>
  &nbsp;·&nbsp; <a href="https://www.codealong.com">codealong.com</a>
</p>

> **Early days.** The app works day to day, but it isn't on the App Store or TestFlight yet: for
> now you build it with Xcode and install it on your own iPhone.

## What it is

[Codealong](https://www.codealong.com) is a Mac app that keeps track of every coding
agent you run (Claude Code, Codex, OpenCode, Antigravity and Cursor, on every account) and shows
what each one is doing and which ones need you. Codealong for iPhone takes that with you.

Link your phone with your Macs once. *Queue* shows what needs your attention across all of them.
*Sessions* lists all your unarchived sessions. Open one to read its
conversation and reply to it, allow what it wants to run, answer its questions, or start a new
session on any Mac, without walking back to your desk.

The phone is another of your devices to your Macs, so it talks to them the way they talk to each
other: directly, encrypted end to end, with no Codealong server in between.

## What you can do

**See what needs you.** The app opens on *Queue* the first time, and after that on the page you were
last on. In *Queue*, what goes ahead of the rest comes first, under *Ahead of the rest* (anything
moved to the top, that paged you, on urgent work or Loud), then *Needs you*, *Review requested*,
*Ready to merge*, *Due* and *Your turn*, in the same order you swipe through them. A helper with a
question has its own row here. When nothing waits, you see how many sessions are working. Switch to
*Sessions* to see them.

What's in it, and in what order, is your Mac's to say: *Settings › Queue* there. A kind you untick
goes from here too, from the lock screen and from the widgets. *Order* there says whether each kind
goes the longest wait first or the most recent first, and so it does here: the most recent first,
what comes to wait while you're on another is next. *Sessions* by *Needs you first* goes the same
way. With several Macs, each says what of its own is in, and the first you linked says the order. A
Mac older than 0.63 doesn't say: its PRs to merge and its todos aren't listed, and the rest is in
the usual order.

**Search from any page.** Typing in the box finds sessions, by what
was said in them too, and PRs; the Done ones (marked done, with what was made for them still kept
so they can come back whole: a check where the others have the box, and a chip saying how long
that's kept, or *Kept* while something keeps their worktree; on a Mac before 0.54, the ones
archived this week) are found with the rest, after them, and *Archived* on the sessions' heading
lists the Archived ones as well, after the Done and the others that match as closely, and stays on
until you turn it off. A Mac that keeps its
archived sessions off what it sends here is asked for them as they're wanted: the ones a
search finds there, and the ones a PR, a link or a page
open here names, which stay here for while that Mac is away.

The menu at the top left switches between *Queue*, *Sessions*, *PRs*, *Bots* and *Todos*. *Bots* lists
each bot by name with its face and status. Tap one for its conversation. On a Mac that only
shares its bots' sessions, the row opens the session instead.

*Todos* reads the open todos on your connected Macs, in each Mac's order under *In progress*,
*In review*, *Ready* and *Waiting*. Pick *Done* for completed ones, most recent first. Archived
todos stay on their Mac. A todo's row says its description in a line as it reads drawn (no `##`,
backticks or `**`). Pull down to refresh. Tap a todo to see its description, due date,
labels, what it waits on and the sessions linked to it. With remote control on there, you can
edit the title, description, project and status, swipe left to mark it done or reopen it, or
tap *New todo* and choose which Mac keeps it. If your Mac changed it while you were editing,
refresh and open it again. Older versions of Codealong on a Mac need an update to share todos.

*Sessions* includes older sessions and those in no project. Choose *Recent* for the last active
first, *By project* to go worktree by worktree (tap a worktree to fold it away, or its ✎ to start
a session in it), or *Needs you first* to put waiting sessions above the rest. Sessions hearing a
meeting (*Listening*) and those pinned on your Macs have their own sections. Pin or unpin one
from its long-press menu. Tap *Show N snoozed* beside *Pinned* to see snoozed pins.

*Recent* and *By project* lead with your orchestrators' sessions (*Orchestrator*), as
the Mac's Sessions does: the one that keeps watch over the project picked, or under All every one,
each saying what it keeps watch over where another session says its worktree, and never among the
sessions it watches (an orchestrator that's a bot, on a Mac of 0.42 or later, is listed once, with
the bots where they're listed, and can be archived as any bot's session can; one that isn't can't). The sessions your bots keep going (a Mac of 0.41 or later) lead them, under
*Bots*, by the bot's name: its page says whose it is and which of its sessions (*bot:security,
session 3*), and a search finds it by the bot's name or `bot:security`, among the rest. A bot's earlier
sessions are archived, and waking, pausing or starting a bot afresh is its Mac's (on a Mac of 0.48
or later, its page here does them too). A Mac of 0.48 or
later shares its bots themselves: their faces lead *Bots*, each with where it stands at its corner,
as the band of faces leads the Mac's Sessions, and of those bots only the sessions of the ones that
need you, have something for you, are working or hear a meeting (a recording light at the face's
corner) are listed under them. A tap on a face opens the
bot's page: its face, where it stands and its status line, then your conversation with it as its
Mac's panel shows it, in the order it was said (what you wrote, its replies and what it said by
itself, what it said along a turn of yours folded into a line with the latest that opens to each,
from a Mac of 0.58 or later, the turns something else woke it for folded into a line you can open,
where another of its sessions took over). Its
asks to you stay over the box at the foot however much is said after them, as the Mac docks them: the
oldest open to answer, its choices as
buttons, the one it recommends marked, and a box for an answer of your own, one tap answering a
single question; several shown one at a time with a strip of them to go between them, a pick going on
to the next and *Answer* sending them all once each has its answer; or *Dismiss*, which closes it and
tells the bot quietly to drop it, as the Mac's does; and any others a line each under it, with how many
of its questions you've answered, a tap bringing one up in its
place. They fold to a line to read the conversation above them, as they do by themselves when you
write in the box, and in the conversation an open one is a line too, which brings it up over the box.
The question showing and its choices stay in sight while what's said ahead of them scrolls, for one of
several and for one with plain choices. The pictures it shows you, in what it says and in what it asks, show
in their places (a choice's under its button), and the files it links or names open on a tap, read from its Mac (0.62 or later). Files it puts in
front of you are the card a session's are, where it did, above its reply about them (0.66 or later).
A choice that merges a PR (a Mac of 0.55 or later) is set apart
from the rest, as the Mac's tray has it: the bot's label for it, the PR, the commit and how it
merges, its own button (*Squash and merge #12*, *Add #12 to the merge queue*), and the terms it merges
on, asked of GitHub again at your tap (a Mac of 0.67 or later with remote control on; an older one has
it picked there). In the button's place it says that the PR merged, closed or moved on since the bot
asked. One that
archives idle sessions (0.66 or later) is set apart too: each session with why the bot thinks it's
done with, a check to keep any open, or why it can't be archived any more (*Working now*, *Active
since it asked*), and a button that archives the ones left checked, each looked at again first, on a
Mac of 0.67 or later with remote control on; an older one has it picked there. One
that's answered, dismissed or withdrawn folds to a line (*Asked you* or *Dismissed*, and what it
asked, with *Merged* or *Queued* where its merge answered it, or *Archived*) that opens to its questions with what
you picked, and what you answered stays in the conversation as yours, a question's header beside
each answer. A box at the foot writes to it, as yours (remote control on there, as for a reply),
with photos, files or a pasted image, as a reply takes them. While its session runs and doesn't wait on you at a
prompt (a Mac of 0.50 or later), what you write goes straight to that session, as from the Mac's panel: it
shows at once as *Sending…*, then *Sent*, and with when you sent it once the conversation has it, or, while
the session's turn goes on, as *Queued until this turn ends* with *Send now*, *Edit* and *Remove*; the
bolt in the box sends into that turn at once, and Stop is in send's place while a turn runs and the box is
empty. Else the bot takes it and its session gets it when it can, and a line there and on its session's page says
how many messages wait, and for what (*3 messages wait for its turn to end*). What its session left running in
the background is a line over the box that lists it, each with its Stop, as on the session's page;
and *Run* beside a shell block in what it said runs it as its session's
do, the command then showing in the conversation as one you ran, with what it printed (a Mac of 0.56
or later). Its session and the PRs that's on are in
the ⋯ menu, and the session a tap away from each of its turns, and a link to a bot opens its page. The ⋯ menu
also starts it afresh (a new session takes over from its notes; *Wake now* with none), pauses it or
resumes it, and lists its earlier sessions to open. Paused, on a Mac of 0.71 or later, only what you
write wakes it: its schedules are skipped and what others send it waits until it's resumed, as its
page says, and its session's row has a *Paused* chip; an older Mac skips its schedules alone. Its open asks show the same way over the
box of the session it keeps going, answered, dismissed or folded there as on its page. A full session a bot started
(not a helper) says *Started by* and the bot's face on its row, as the Mac's row does, and its ⋯ menu
opens the bot. An orchestrator's page says under its title when it last looked, or that it's off, and folds
each look that found nothing into a line (*Looked 3 times: nothing new*); it isn't marked done,
archived or pinned, since its next look would only start another, and it's turned off on
its Mac. A bot is snoozed as any session is, from its page or its session's, and stays so as it goes on in
another session until it asks you something new (on a Mac of 0.68 or later, where it keeps watch over a
project). The pills over the list narrow it to one project; a
project that lives on two Macs is one project here. Each session has the emblem its Mac gave it
beside its title, an emoji or a small drawn picture for what it works on, so you know it at a
glance as you do there. Under its title a row says what it's doing and where it is, as the Mac's
rows do: its account and its worktree, by its repo where the worktree was made for one piece of
work (its own name says little) and by its name where it's reused for one after another, after the
project under All. Its time is how long its state has lasted, or, while it works, how long it has
worked on what you last asked, which the line of what it's doing doesn't say again; the headless
runs its commands started are counted there while one is at work or waits on you. While the app is open, a short sound says when a session on any of your Macs starts
to wait on you, as the Mac's do: a pop when it needs you, a lighter tink when its turn ends (turn
either off in the Macs sheet; neither plays with the phone silenced, nor while a session on one of
your Macs is listening to a meeting).

**Read any conversation.** Each session's conversation shows as it does on the Mac: replies as
formatted text with tables, nested lists, code you can copy and slides to go through (an
Antigravity artifact's carousel) and the sessions and bots an agent names as links that open them
(a bot's page, or on a Mac before 0.48 the session it keeps going there), a web image a reply shows as
its words, a link that opens it in your browser, what Codex writes for its own app to draw (a piece
of writing to use elsewhere on a card, its versions to pick between and copy; a comment on lines of a
file; its steps in git as one line, their PR a link; and the follow-ups it offers, which a tap puts
in the box), your prompts with their images
and their Markdown drawn too (kept as you typed them), the commands that ran and
what they printed (the whole of it read from the Mac when you open one it cut to its start and
end, up to a megabyte), and the questions an agent asked with what you picked. Calls in a row are one
line that says what they did, in the agent's own words where it has them ("Find the callers · Read
a.rs and b.rs · Run the tests", from a Mac of 0.61 or later, for a harness whose agents say what each
command is for, as Claude Code's do) and in plain ones elsewhere ("Edited 2 files and ran 3
commands"). Each finished turn's work folds into one "Worked for 2m · Ran 19 commands · 1 failed"
line above the reply that ended it, as the Mac draws them by default. A tap opens either, each call
with its command after what it was for, or what went wrong and the code it exited with. A call that
failed is on a line of its own until the agent goes on from it, the error that ended a turn shows as
one under the agent's last words, and a turn still going, one that ended without a reply, and a
call that made a page, handed you files (pictures up to 20 MB show in place, and a tap opens most
text files on a page of their own, scrolled to the line named if any, and pictures, films,
recordings, PDFs and the rest in Quick Look, read from its Mac and cached here;
local file links written in an agent's reply open the same way, and a picture a reply shows from
its Mac, `![chart](/tmp/chart.png)`, in a paragraph, a list or a slide, shows in its place with what it's
called under it, read from a Mac of 0.53 or later; an older one leaves its words, unless the reply
links the file too; and a file or folder a reply only names, as code or from the folder its session
works in, `` `src/pay.rs:42` `` or `[the plan](docs/plan.md)`, opens on a tap as it is now, once a Mac
of 0.60 or later has said it's there)
or asked you questions stay in view.

What an agent puts in front of you (`codealong present`, or its harness's own way) shows in the
place of the call that did it, under what it said of it: pictures in place, and films, documents and
folders a line each. On a Mac of 0.60 or later a folder says what it holds and opens to it, its
pictures side by side and its own folders a tap further in, *Filter this folder* narrows it to the
names with every word you type (`-word` leaves out those with it) and, on a Mac of 0.61 or later,
finds what's in its folders too, and *Files* in the session's menu lists
all it showed you, the latest first. What macOS protects on that Mac (a file in its Downloads, say)
says so and waits until you say to show it, since macOS may ask about it on that Mac's screen.

A local HTML file opens in its own preview so the page's controls work. While the page is open,
the phone asks its Mac for the pictures, movies, audio, scripts and stylesheets the page names
in its folder and subfolders, or a folder up (`../theme/base.css`, a Mac of 0.61 or later, inside the
session's worktree or the folder it showed you), and for images and fonts in those stylesheets. Movies load as
you play or seek. The preview stays on that page. It blocks web requests, files elsewhere
and JavaScript that uses `eval` or `new Function`.
The Mac checks references in HTML up to 8 MB and in up to 16 stylesheets of 1 MB each.
Files named only by JavaScript aren't shared. An older Mac needs an update to send the assets.
Share sends the HTML file itself.

The PRs and commits a message in a session names without a link, by number (`#1075`, or `infra #574`
for another repo's) and by hash, are links too, where the session's repo is on GitHub and a Mac's
PRs say the number can be one: a PR this phone lists opens its page here. A review an agent wrote for
Codealong is a card of its verdict and each comment under its file and line, and of what the PR asks you
with the answer it suggests, rather than the JSON it's written in.

The prompt a session was started with is a card where you didn't write it: another session's agent's
says whose brief it is over its first lines, and Codealong's, for its review of a PR, says which PR
and names the files it gave with it. A tap opens it to the whole, and it isn't pinned at the top as a
prompt of yours is. What Codealong sent a session by itself (a PR's news, a helper's, a schedule's
run, a review handed back) is a card that says it in a line ("ana requested changes on #397", "Main CI · new
output", "2 reviews: #7, #8", the PR and each helper it names a link), and a tap opens it to
the whole message;
another session's message is a card on one line: who sent it, as a link to that session (one its
own side conversation sent links to that side conversation), *FYI* where it was sent as one, and as
much of the message as fits, which a tap opens to the whole where there's more, or a link in it,
and a long press copies. A session moved
to another account on its Mac, or handed off to another provider's, says *Moved to* and the
account on its row (from a Mac of 0.35 or later, only where that Mac says it moved, so not one
handed off with the original kept open), and at the end of its
conversation a tap goes to the copy that carries it on, which says what it was moved from. Where its
Mac (0.35 or later) says it goes on as that copy, which it no longer sends to or resumes, its page has
no box of its own: a line in its place says where it went, and *Open it* opens the copy, whose box is
the one to write in. A helper says whose helper it is, the session that started it, and once that
session has moved, its copy. One
that's been going back and forth with another session lately (four messages or more, the turn
passing between them twice, in two hours) says how many on its row (↔ 6), and its menu lists the
sessions it has been messaging and the others that own its PRs (each once, with all it owns: "#12
and #13’s owner"), each a tap away. Scroll up to read
further back, with the prompt you're reading the answer to pinned at the top and a button at the
foot that goes back down to the newest. A session running
inside Codealong on your Mac streams its reply as it's written, each message staying in sight until the conversation has it, and one that only waits on a command
says which at the end of its conversation: one you allowed in your terminal (*Running in Ghostty*)
or one its turn left running in the background. A line above its box counts the commands its agent
left running in the background (a Claude Code session's shells and Monitors, a Codex thread's
background terminals), and a tap lists them with where each stands and the last of what it printed,
read again as it runs. When a command needs input in a Codealong terminal on a Mac of 0.51 or later, a card opens with
the last few lines (an older Mac asks you to answer on the Mac). Tap its heading to fold it down to
a line or open it again. Folding keeps your draft and sends nothing. Each new question opens the
card again. Tap the output—or *Terminal* in the session's menu while that Mac is online (0.51 or
later)—to open the Terminal sheet, which shows each of the session's Codealong terminals as a tab,
live in color at its Mac's size (drag sideways or pinch to fit its width). With remote control on,
you can answer from the card (with its row of keys and a line to type into, hidden for passwords) or
in the sheet with the phone's keyboard and a bar of keys it lacks, scroll back by dragging up or
down when it fits on screen, and open a *New shell* in the session's folder. Under remote control
too, the sheet's *More* menu pastes (confirming multi-line pastes that would run as they're pasted),
toggles *Fit to this phone* until the sheet closes, and closes a terminal you opened or one a command
ran in, hanging up on what runs there, as the × on its tab on the Mac does (a Mac of 0.54 or
later); not the one the session itself runs in, which Mark as done ends.

A session that another app on its Mac runs (one its `config.toml` hands sessions to, on a Mac of
0.60 or later) says which on its row, and that it's answered there in the place of its box: its Mac
sends it nothing, nor goes on with it anywhere else.

A session whose helper waits in its terminal before it starts (Codex's review of a repo's hooks)
shows what the helper is asking. Answer from the helper's line on the Mac.
A reply its provider's safety filter blocked is one line in the conversation, saying whose filter it was, how
many in a row and what the agent did then (*Google’s safety filter blocked 2 replies · it tried again and
went on*), with what it was told a tap away; over the box and on its row it's said quietly until your next
prompt, since the answer may leave something out. Where that ended the turn, the box has whose filter, all it
said and what to do instead over it, with no *Try again*, which would likely be blocked too, and the session is
*Flagged* from then on: by default its Mac sends it nothing by itself (from a Mac of 0.68 or later; an older one
flags a session its provider flagged at all).
One whose last turn ended on an API error says so under its
conversation, in its harness's words, with *Try again* beside it; one stopped at its account's
usage limit says which, when it lifts and whether another account has room (another provider's
too, from a Mac of 0.33 or later); one whose own turn didn't stop there, but whose account is at a
limit its model spends (another session's turn was refused at it, or its usage reads it full with
no extra usage to carry a turn past it), says so before you send it a turn that would only stop
there, with *Snooze until it lifts* beside it; and once a limit has lifted,
*Carry on* beside it tells it to carry on in one tap, without waiting for its Mac to (where it
does, a few minutes after the lift, which it counts down: *Carry on now* meanwhile) or typing it; one its
account's sign-in was turned down for says so too, and whether Codealong carries it on once the
account is signed in again on its Mac, with *Sign in* beside it where its Mac can do that for you
here, on a Mac of 0.42 or later (`/login` in its box signs in nothing from the phone, and says so).

**Work through what's waiting.** Sessions that need you, PRs waiting on your review or ready to
merge and finished turns come one after another, in the Mac's order: the ones ahead of the rest
first, then each kind the longest waiting first, or the most recent first if you picked that there (a todo that's due opens from the list instead), and the ones you go on from come round again after the rest. While something else waits on you, a line under the
reply box says what swiping left does to the session you're reading, how many more wait and which comes next: it marks it
seen and goes on, or marks it done where its Mac says its work is finished (a PR of its merged, a
todo of its done, its own status line) and it only waits for you to read it. Opening one doesn't
mark it seen, so one you read and go back from is still waiting. Tap the caret in the box to do something else
instead, and go on as you pick it: leave it as it is (to come round again after the rest), mark it
seen or done, archive it, or snooze it for a while (1 hour, 3 hours and tomorrow morning are a tap each,
the other times under *More snooze times*). The next one says in a line how the one you
left went (done, archived, snoozed, sent) for a few seconds, or until you write or scroll; a tap on
it shows all its Mac said, such as what Mark as done stopped and cleaned up, and one that didn't
go as asked stays until you dismiss it. Mark as done from a menu (a session's, a row's or the caret's) first asks about its
helpers whose work isn't over, as the Mac does: make them sessions of your own, or end them too
(a swipe makes them yours). Archive, on a Mac of 0.54 or later, ends a session as Mark as done
does, holding on work under way and asking about its helpers alike, and removes the worktree made
for it at once rather than keeping it a few days, so it's Archived rather than Done; on an older
Mac it only archives it. Swipe
right to go back to the one you came from, leaving this one as it is. One you replied to, one
still working, and one waiting on you to allow something are left as they are, and holding *Send* sends and goes straight
on, or marks it done after too. Allowing a call, answering its questions, or settling the last of its bot's asks goes on
by itself too, as the Mac's Queue does, in a session you opened from Queue or went on to, saying on the
next how it went; it stays where you turned a call down, allowed a move to another account, are writing
to it, or it waits on you for more, and in one opened from Sessions, a link or a notification. A PR's page has the same line under its review box: swiping on from a review you haven't given
brings it round again later, the caret there snoozes it instead, and a review you give goes on by
itself once GitHub has it. The next one is read ahead,
so it shows at once. On the last one the line says nothing else waits, and going on goes to a page that says so,
with how many sessions are working and a light going round its check for each; whatever comes to wait on you while it's open shows up there,
a swipe away. Replies an
agent suggested for a session (a supervisor going over what waits on you, with `codealong session
suggest`) show above its box, in a card of suggestions' color whose sparkle says who suggested
them: tap one to send it, or hold it to change it first. What's said of a session over its box
(cut off, signed out, a usage limit, seen by its agent) is said in a whole sentence.

**Pull down for the details.** Drag down on a session's title, or tap it, for what the Mac has in
that session's header, wherever you've scrolled to: its whole title, where it stands and since when,
its worktree, branch and account, what it came of and the sessions that came of it, its PRs, the
files and pages it made, its browser tabs, running commands, labels and todos, and under *Details*
its mode, folder, ID and times (hold one to copy it). Drag it back up, or tap the conversation, to
put it away. A PR's title brings down where the PR stands and its sessions, from anywhere on its
page.

**Follow helpers.** In *Sessions*, helpers appear under the session they work for. Tap one to
open its conversation, or *Show finished helpers* to see the ones whose turns ended. A helper
that needs you shows its question and brings the group to *Needs you*. Pinned sessions keep
their places, and a helper that needs you stays in sight even when its parent is snoozed or
outside the selected project. One started on another of your Macs (Macs of 0.52 or later) is under
the session it works for too, and its page says whose helper it is. A bot's helpers stay its own
when it moves to another Mac. Search finds helpers individually.
A session whose turn is over while helpers it started to report back
still work or wait on you (a Mac of 0.46 or later) is listed with what's working, with a clock
for its mark, and its row and the end of its conversation say how many it waits on and for how
long.

**Act on a session**, on any Mac that has remote control turned on:

- reply to it, or slip a message into the turn it's taking right now, with photos, a pasted
  image (screenshots and the like) or any other files (on a Mac of 0.69 or later, up to 20 MB each:
  a log, a PDF) attached, which the agent gets as the Mac's paste does; a
  message its harness holds until the turn ends shows at the end of the conversation, with *Send
  now* to put it in the turn at once, *Edit* to take it out into the box, and *Remove* so it's never
  sent (where Codealong runs the session and holds them itself, *Edit* and *Remove* whether or not
  the turn could take one sooner, and what it held goes back in the box, once, when the turn it
  waited for is stopped or ends on an error); another session's message it holds shows as its card,
  and so does one of Codealong's own (a PR's news, a helper's, from a Mac of 0.44 or later), saying
  *Queued*, with *Send now* and *Remove* but no *Edit*, since their words aren't yours. Once one
  has waited a minute it says how long too (*Queued 6m, until this turn ends*, a card's *Queued
  1h 57m*), so a message held for hours doesn't look as fresh as one held a moment. A message shows
  at the end of the conversation from when it goes until the session's record has it, looked for by
  what it says, and so do what you say with a No, your answers to its questions, and the prompt a
  session you start here begins on;
- write to it in your project's words: where iOS would correct one it doesn't know ("kubectl" into
  "June to"), the box keeps it, or puts in the one a slip was for, going by what the session's
  agents wrote and the names on your Macs' boards. Go back and write a word again, or undo its
  correction, and it's kept from then on;
- sign in one of a Mac's accounts that wants it (Claude Code's and Codex's, a Mac of 0.42 or
  later): its Mac, in the Macs sheet, lists its accounts and how each stands there; *Sign in…* has
  that Mac run the account's own sign-in, and you sign in on the provider's page, which opens here,
  entering the code it shows or pasting back the one the page gives. The sign-in is made and kept on
  that Mac;
- *Carry on* a session Codealong runs whose last turn was cut off (a Mac of 0.41 or later): its Mac
  takes it up again and tells it to carry on;
- allow or deny what it wants to run (or deny it and say what to do instead), deliver or drop
  another session's message it holds for you (or *Always deliver*, a Mac of 0.50 or later, which
  lets that account's sessions take other sessions' messages from now on), *Resume & send* or drop another session's message
  Codealong holds because the session isn't running (a Mac of 0.45 or later: it says where it
  resumes, and warns where the session skips the permission prompts its sender asks), *Move* a session whose own agent asks to go on under
  another account (a Mac of 0.38 or later: it says whether the conversation carries over or is
  handed off, and warns where that account skips the permission prompts this one asks; once its
  Mac lists the copy, the page goes on as it), let its agent read a session a boundary keeps
  from it, or *Send* its message out of the boundary it's in to a session outside (a Mac of 0.50 or
  later: the card names that session, as a link, and the boundary, and *Deny* keeps it in; where that session
  has stopped, from a Mac of 0.68 or later, it's *Resume & send*, saying where it resumes, and *Ask* where it's
  a question to a teammate; where that session is on another of your machines, from a Mac of 0.69 or later, the card
  has exactly what goes, its pictures too, with that session's account and whether a boundary keeps it there, and
  only you *Send* it, here or on its own machine), let a schedule its agent set up run the shell
  commands it was given (a Mac of 0.70 or later: the card has its name, when it runs, each command
  whole and where they run, and *Allow* is asked only once; its turn is over meanwhile, so what you
  write goes to it as ever), read what a
  tool that runs code is asking to do in a session Codealong runs (what it's for, then the code as
  written, with *Show JSON* for the whole request), open a link an MCP server asks a Codex session
  to open (a Mac of 0.55 or later: Codex's ChatGPT apps asking you to sign in to one, or reconnect
  it): *Open link* opens it in your browser, then *Continue* tells its agent, which tries again,
  with *Open again* beside it, and answer its
  questions (what its Mac can't answer for you says where to go: "Answer in Ghostty on MacBook
  Pro", and why), folded to a line over the box while you read (the question with its bold and
  code, as on the call's line and a bot's *Asked you*) and brought up from that line, each
  question laid out as its agent wrote it (paragraphs, a list, links) and each choice with what it
  would look like under it, where its agent drew one (a mockup, a draft; a Mac of 0.52 or later): the card
  over the box stands in for the call's line in the conversation until it's answered, and once
  it is, what you answered stays in the conversation as yours, where you gave it, a question's
  header beside each answer (or the question, as Markdown, where it has none), as the Mac shows it. Messages
  Codealong holds for it meanwhile (another session's, its side conversation's; a Mac of 0.41 or
  later), which would answer what it asks if they went now, show on that card with who sent them
  and when, to *Discard* without sending, or, on questions that take words of your own, *Use as
  answer*; the rest go once it's answered. A dialog of
  Claude Code's own (its offer to make auto mode the default, a command's list of choices), which
  a Mac of 0.26 or later reads off a session's terminal where it can read it (Rex, tmux or
  Codealong's own terminal; in another terminal app it's answered there), is a card of its choices
  alone, picked there as you'd pick one, with *Cancel* pressing Escape. A form an agent asks a
  session Codealong runs to fill in (a Mac of 0.32 or later: an MCP server's form, or the
  harness's own questions there) is its questions, each asking for what its field takes: only its
  choices, words its field names ("A whole number from 1 to 5"), or a key or password, hidden as
  you type it; what the form is for shows above them, *Answer* waits for the fields it can't go
  without, and *Decline* tells the agent, which goes on;
- turn on *Accept all* (*Dangerously accept all* in the menu) for a session Codealong runs (a Mac of 0.63 or later), under the answers on
  the card of a call it waits on or in the menu beside send: its Mac allows that call and its tool
  calls from then on for you, while plans, questions and links still ask. While it's on the
  menu says *Accepting all* in red, a line over the box does while the box is closed, and the menu
  turns it off. A bot that's set to ask before it changes anything
  doesn't take it;
- stop its turn, with the square that takes send's place while it runs, or a command its agent
  left running in the background, from the list above its box;
- switch a running session's model, effort or mode (the levels its model takes: from a Mac of 0.50
  or later, a Codex model older than the newest offers no *Ultra* or *Persistent*; a Claude Code background job's too, from a Mac
  of 0.18 or later, and a Codex app thread's from its next turn, as one Codealong runs takes a
  switch made while its turn runs or waits on you, from a Mac of 0.32 or later, and its model and
  effort while it isn't running, from a Mac of 0.33 or later, its mode then from one of 0.70): the mode of one in a terminal by
  Shift+Tab pressed there, a background job's from a Mac of 0.21 or later, said in italics until its
  next prompt shows it took;
- run a command its agent wrote for you to run: *Run* beside a shell block in its reply (asked
  first) runs it in a terminal on its Mac, as you, in the folder it works in, and the session is
  told what it printed once it ends, as Run on the Mac does; a message that starts with `!` runs
  the same way. A block with no language gets Run when each of its lines starts with a command
  that Mac has. Needs a Mac newer than 0.22. From a Mac of 0.47 or later, a command run in its
  terminal shows in the conversation as one you ran, led by its `!`, with what it printed and a
  line saying how it exited, that it printed nothing, or that only its last lines are there;
- resume one that isn't running, where, on what model and in what mode you pick (a mode on a Mac of
  0.70 or later, the one it goes on in by itself checked): in Codealong where its account
  offers that, as its Mac does (there on the model it was on unless you pick another), unless you pick another place, each saying what it is (a new tab
  in front, no window, on the app's own model) as the Mac's place chip lists them;
- fork it: from a Mac of 0.58 or later, *Fork* in its menu opens a copy that waits for your next
  message, and holding a reply or a prompt of yours offers *Fork from here*, a copy through that
  reply, or one from just before that prompt with the prompt in its box (the first message, or one
  that commented on a page, asks for your edit first; a Codex update offers *Fork after this turn*);
  the copy runs in Codealong on its Mac and shows here once it's listed. From an older Mac, *Fork*
  forks it in the background there and holding a prompt offers *Edit from here*. Or mark it done
  (closing it where its Mac can);
- have its Mac mark it done by itself once a turn finishes with nothing left for you (a Mac of 0.57
  or later): hold *Send* and pick *Send and mark done* (⌥⌘⏎ on a keyboard), or write `/done` and the
  prompt in its box; for the turn it's taking, *Done after this turn* in its menu or its row's, or
  `/done` alone. Its row and page say it's on, with *Cancel* beside it, and where the turn asks you
  something, leaves a next step, ends on an error or leaves changes unsaved, it stays open and says
  why it wasn't marked done;
- ask a Claude Code, Codex or Antigravity session something on the side (*Ask on the side* in its menu, or
  `/side` and a question in its box, as on the Mac): a throwaway copy of its conversation answers
  on its Mac as you watch, saying how long it has been at it, and the session carries on and never
  hears of it. Follow-ups go to the
  same copy until you close it, and the earlier ones are there to read, go on with or delete, each with
  the speech bubble the Mac gives one: dots while it answers, filled blue with an answer you haven't
  seen, an outline once you have. One that finishes brings its session back to what waits on you, and comes up as you open it. What
  you ask while it answers waits for the turn it's on; on a Mac of 0.47 or later, Stop (in the
  send button's place while the box is empty) stops that turn and puts what was queued back in the
  box, the bolt or a long press on Ask sends a question into the turn at once, and a queued one has
  Send now, Edit and Remove beside it.

A running Claude Code session with Remote Control on opens in the Claude app from its menu. Its
menu also lists the browser tabs it works in or opened through Claude in Chrome (a Mac of 0.41 or
later), saying where and when: a web page opens here, and one on its Mac itself (`localhost`) is
only named.

Renaming, archiving, marking seen, *Mark as unread*, *Move to top* (first in every queue, on every
device, and listed under *Ahead of the rest*, until you send it something or see its finished turn;
*Back in line* undoes it; one an agent moved, an orchestrator say, has its comment above the box:
who moved it and why, which × hides without moving the session), *Urgent* (there while its agent
says its work is, to clear it: until then it goes ahead of the rest each time it waits on you; its
row says so, and above its box, as for one that paged you, is why, with what ends it a tap away),
*Loud* (from a Mac that knows of it: a session you want to hear from first, the opposite of *Quiet*,
goes ahead of the rest each time it waits on you, keeps the lock screen's line there while it works,
and has its Mac tell this phone each time it stops, until you turn it off; of a bot's session it's
said of the bot, whichever session it goes on in), *Snooze* (off what waits on you until the time
you pick, on every device; a session whose last reply says its work goes on later is offered a
snooze until then, above its box and first in its menu, saying who read the reply so (Jev, or the
agent that tagged it) and never beside a question it asks you, nor for a bot's session, whose reply
names when something it watches is due, and one stopped at its usage limit a snooze until the limit
lifts, beside the limit's note; where its account is out of credits too, or the limit says no time,
that's *Snooze until it has room*, which its Mac ends as soon as the account has room again, the
lift (or a month on) at the latest, and its row says *Room* in place of a time, from a Mac on 0.34
or later; from a Mac on 0.38 or later, *Auto* comes first in a session's Snooze menu and a review's,
as the Mac's ⇧⌘H, picking a time and what ends it sooner from where it stands: until its limit lifts
or it has room, a day its reply puts the work off to, until CI finishes on its PR, until its turn
ends, or for a while by Jev's read or the time of day, ended sooner by activity on its PR; what ends
a snooze says so, "Snoozed until CI finishes") and *Quiet* (its turns stop waiting on you; it comes
to you only when it needs you) work with any Mac, remote control or not, and so do *Labels*: the
labels you put on a session there, as todos wear them, shown on its row and under its title, put on
or taken off from its menu (*New label…* names one its Mac doesn't have yet), and found by name in
the search. Renaming the session a bot keeps going names the bot too, from its page or the session's
(a Mac of 0.60 or later, with remote control on, as a change to a bot takes). A turn its own agent
marked seen says so rather than waiting on you.

**Review and merge PRs.** *Queue* lists PRs waiting on your review under *Review requested*,
longest waiting first unless your Mac has it the other way, and yours that GitHub would merge now under *Ready to merge*. The menu at the
top counts the ones waiting on your review. A session on a PR ends the line that
says where it is with its number, its
icon and a mark for where it stands (checks passed or failing, approved, your move), with how many
more it's on, and so does the line under its title; a tap on the title offers *Open PR*, or all of
them to pick from. Those are the PRs it worked on, whichever worktree they're from, the ones its
helpers have open (from a Mac of 0.55 or later), and its worktree's. By project, a worktree's PR is
beside its name, a tap opening it, and the rows under it show only the ones from other worktrees. The menu's *PRs* page lists every PR your
Macs know, under tabs for yours (*Mine*), everyone else's (*Others*) and *All* of them, each counting the PRs in it that are
your move, as the Mac's PRs view does: pinned ones first (one whose review or merge you snoozed out
of sight until *Show N snoozed* lists it), then what needs you by what it needs
(*Review requested*, your own *Ready to merge*, which leaves out one approved only before its
latest commits, and *Needs work*: failing checks, changes asked for,
conflicts or a branch behind), then the reviews Codealong's agent is still on (*Agent reviewing*),
then the ones an agent of yours is at work on (*Fixing* what came of their review, or *Working* on a
draft), whose merge or work waits on it, then the rest under the tab's own headings (*Mine* and *Others* under All, *Waiting on others* and
*Drafts* under Mine, *Not asking you* under Others), snoozed reviews, and the last week's merged
and closed ones folded away. Yours are the ones opened by the GitHub account
most of your Macs are signed in as; when one is signed in as another (a bot your agents open PRs
as, or a work account), the menu's *Your GitHub accounts* picks which count as you. Open one to see where it stands (checks, whether it can merge, its size, who asked you, its labels, an approval of earlier commits, whose move it is where its review state doesn't say, as the Mac's *Author replied* or *Re-review asked* does), the
sessions that worked on it on every Mac (tap one to open it), the one its Mac tells of what happens on it first, tagged Primary (the session that started a helper that made it, once that helper is done), the bot it's with, which is the one that asks you about it, and how it came to have it (from a Mac of 0.66 or later; its face is on the PR's row too, and a tap opens the bot), your draft review of it if you began one, its description, reviews (Codealong's own first), comments and changed files with
their diffs. The box at its foot reviews it, as the Mac's does: write what to say, then *Request
changes*, *Comment* or *Approve* (only *Comment* on your own PR or a closed one), submitting your
draft with it as GitHub's *Finish your review* does. Once your approval stands, *Approve* reads
*Approved*, or *Approve again* when your review is asked for again. A capsule of one line over the
box, as on the Mac, says where its review stands: how and when you last reviewed it, else Codealong's
own review, with what that suggests (*Suggests approving*) or why it's back (*Asked again*), and its
checks; a tap shows its reviews. What a PR asks you in its description or its discussion (a decision, a
rating, a sign-off) shows over the box first, from a Mac of 0.67 or later, with the answers suggested by
the agent that reviewed it for you, one question at a time: pick one or write your own, and your picks
make one reply, shown as it will be posted. *Post reply* posts it as your comment, *Edit* puts it in the
box to change first, *Approve with reply* and the other verdicts take it with them, and *Dismiss* puts the
questions away without a word. A bot of yours that asks you about the PR has its own card there instead,
or a line says it's getting answers ready, with the reviewer's a tap away. A teammate's agent that sends you
questions about the PR, from a Mac of 0.68 or later, has its card there ahead of the reviewer's, with who asks,
what it says of them and the day it needs the answers by; it's told once you've answered. The PR's row says so
too (*Answers ready*, *2 questions*, *Ops asks you*). *Merge…*, beside its state, is its merge box
as on the Mac: the way to merge and the commit's words, auto-merge, the merge queue, updating the
branch, ready for review and the branch's deletion. Your Mac's `gh` does it as you, so reviewing and merging need remote control on
that Mac; reading and snoozing a review don't.

**Start new work.** The box at the bottom is the session it would start, as the Mac's quick panel's
is: its line says where that is, and as you write in it the parts of that line are menus beside the
arrow that starts it. A few words are a search first, so the arrow is quiet for them, though it
starts them too. The parts are the repo (a sheet of the Mac's repos under
their projects, each saying where a session would start in it, or *General chat*, in a folder of its own and
no repo), the worktree in it (the main
checkout first, then *New worktree* and the ones ready for new work), the Mac where there's more than one (each saying how busy it is, *Calm*, *Busy* or
*Strained*, as its machine menu and the Macs sheet say it; the Macs sheet says too when its disk
is getting full or almost full, from a Mac of 0.54 or later), which keeps the repo where that Mac
has it, found by its GitHub repo whatever that Mac calls it,
and the agent: the account, model, effort (its *Default* saying what it comes to, from a Mac of 0.44
or later, and only the levels the model picked takes, from a Mac of 0.50 or later) and place, each place saying what it is as the Mac's Runs
in row does (a start in the Codex app goes on the model picked, as its Mac makes the thread on it).
*Incognito*, in the agent's menu, keeps the next session apart from your others, on a Mac of 0.68 or later: its
agent isn't shown them nor theirs it, but for the helpers it starts, and what you write is suggested to nobody
else. The sunglasses in the box say it's on, for that one start, and mark such a session on its row and under its
title; you see it as any other. A new worktree is made by the harness on its
command line where it can (Claude Code's and Cursor's `--worktree`), and by Codealong otherwise, in the repo's
`.codealong/worktrees` from its default branch: for Codex, OpenCode and Antigravity from a
terminal or the background, and for any session Codealong runs itself (from Macs since 0.28). A repo picked starts where new work goes in it,
which follows the place picked: where the account's place moves a session out of the main checkout
into a worktree of its own before it changes anything (a Claude Code background job, from Macs
since 0.24), it starts in the main checkout whatever work is under way there. The + in the box attaches
photos, from your library or the camera, and files, and an image pasted into it attaches too; they go with the prompt as they go with a reply. As you type, it finds sessions by what was said in them. Over the box,
where the keyboard never covers it, is who else could take a prompt: up to three bots, the ones of the
project you've written to most in the last month, each with the account and model it answers on (on Macs of
0.69 or later, and there at once); whom the Mac you pick suggests,
when it has Jev's suggestions on, a tap from having it (a session, or a bot); and *Another bot or
session*, which lists them all to pick from or search; under those, another worktree to start it in,
and a line says when a session may already be doing it. What's suggested never changes what the arrow does. A bot is suggested by what it's on and what its settings
on a Mac of 0.64 or later say it takes, and its page opens once it has your words. Or name the bot
yourself: `@` at the start lists your bots as you type (`@ops`, or `@mac-mini/ops` where two Macs
have an Ops), and the arrow hands it what you write after its name, whatever the Mac would
suggest, or a line over the box says why it can't.

**Improve Codealong.** The lightbulb on every screen (the list, a conversation, a PR, the Macs
sheet) takes a picture of that screen, brings the list back onto this app's own source on one of
your Macs (a checkout of [codealong-ios](https://github.com/codealong/codealong-ios) or a fork of
it, its main checkout on a connected Mac first), and asks how to improve Codealong: describe it
and start, and the session gets your words with the picture after them, as the Mac's own Improve
Codealong button sends its windows. With no Mac holding this app's source it goes to the Mac
app's, which a Codealong from October 12 or later marks. Moved to a Mac that hasn't got that source, it
waits for you to pick another Mac or a repo rather than start in one of that Mac's own.

**Talk with your queue.** The sound wave over *Queue* has you talk with everything that waits on
you, both ways at once and hands free: it says how much waits and what's first, then goes through
it, as one of your Macs has it in its queue, with the sessions on that Mac's other machines. Say
*next*, *go back* or *say that again*; answer a session, or each of a bot's questions, in your own
words; *let it run that*, *approve it*, *merge it*, *snooze it until tomorrow*, *that one's done*;
ask about the one you're on, or about all of it; and *open it* to see its page while you go on
talking. What you can't take back is said back and shown first, with *Cancel*, which fills as the
time to press it runs out: five seconds for a reply, eight for a command let run, a review or a
merge. Say *cancel* or *wait* and it stops too, and its time stands still while you speak. That's on
its page here, over the list once you put the page away, and on the lock screen, where it goes on
with the phone locked or in your pocket. With a project picked it has that project's alone, and with
a Focus's filter on, that Focus's.

It's an experiment on the Mac, off until you turn on both *Queue* and *Voice* in *Settings ›
Experimental* there, on a Mac that's awake and connected with remote control on. With none, it says
why. The voice is a model's, as *Talk* with a session is (below), so **what you say leaves your
phone**, and what waits on you goes to it from that Mac as you go through it: names, what you first
asked, todos, what your agents last said, and what they ask or wait to run. What you meant is worked
out by that Mac's decision model, which has your words, the names and what the one you're on asks.
The first time says so, and waits for your OK. It takes the place of *Hands-free*, whose shortcuts,
Siri phrases and Control Center button start it.

**Listen.** The microphone in a session's box, or a bot's, has it listen through your phone: tap it
to talk with it, and what you say goes to it as yours each time you pause, with nothing to send.
Hold it for what else a session can do with what it hears, as the Mac's *Listen…* does: *Notes* of
a meeting, *Coach* for a few short lines to glance at, *Requests* for a todo for each thing asked
for, or your own words. The box says how long it's been, the words as they're heard and what a
coach would have you see, and the square stops it. It goes on with the phone locked or in your
pocket, with a line on the lock screen and your Watch that stops it too. The phone turns what it
hears into words itself, and its Mac does the rest, so the transcript and the notes are there as if
the Mac had listened. While that Mac is away or asleep, the phone keeps the words, hours of them,
until it's back or you stop, and hands them over then. The
microphone gives way to *Send* as you type and to *Stop* while the session works: *Listen* in its ⋯
menu starts it then. It needs a Mac of 0.63 or later with remote control on
and *Voice* turned on (*Settings › Experimental* there). An archived session can listen too, and be
talked with, on a Mac of 0.64 or later, which takes it out of the archive as it begins. On *Queue* the same microphone writes
what you say into the box, to start a new session with or send where its suggestions say: read it
over first, since nothing goes by itself there.

**Talk.** *Talk* in a session's or a bot's ⋯ menu, or by holding its microphone, has you talk with it
out loud, both ways at once and hands free, as the Mac's *Talk* does: ask how it's going or say what
you want done, and a voice answers, reads out its replies as its turns end, and stops when you talk
over it. The box says what they're doing and shows what's said, with *Mute* and *End*. It goes on
with the phone locked or in your pocket, with a line on the lock screen that ends it, and from one
network to the next. The voice is a model's, on an account of that Mac's that has one (today Codex's,
on a ChatGPT plan with voice), so **what you say in Talk leaves your phone**: the sound goes
straight to OpenAI, and so do recent messages there and the replies it reads out. The first says
so and waits for your OK. It needs a Mac of 0.64 or later that's awake and connected, with remote
control on and *Voice* turned on there; if the phone loses touch with that Mac for a minute, it
ends.

**Get notified.** With the app closed too, a notification when a session asks you something, with
its question, and each time a *Loud* one stops, with how; a tap opens the session. Each Mac sends
its own through Apple's push service, sealed so that only your phone can read it. It takes a push
key from your Apple developer account ([below](#get-it-on-your-iphone)).

**On the lock screen and your Watch.** What waits in *Queue* at a glance on the lock screen, in the
Dynamic Island, at the top of an Apple Watch's Smart Stack, and in CarPlay. It's drawn as a line
coming toward you: the one *Queue* opens on first and largest, the rest behind it by emblem under
*Queue*'s own headings (ahead of the rest, needs you, reviews, your turn…), and a light further back
for each that's working, with how many there are of each. One that comes to need you moves up the
line. The first three are under it by name, with how long each has waited. A tap opens *Queue*; a
prompt you'd begun is kept above the list, with *Go on*. It's on glass, your wallpaper showing
through, unless you've turned on Reduce Transparency. It's there only while a session needs you (it
asks you something, waits on a call to allow, stopped with an error or paged you) or a *Loud* one
works or waits on you, which as it works is named under it before what only waits its turn, and gone
once none does, whatever else waits. *On the lock screen* in the Macs sheet can keep it there
always, or never. iOS lets it come up only while the app is open, and it never sounds. It changes
while the app is connected, and after that says when it was last so, with an arrow beside the time:
press it, on the phone or the Watch, and your Macs are asked again without the app opening. The
Watch needs no app of its own for this line, only the iPhone in reach.

**On your Watch.** Codealong's own app there talks to a session, a bot or a new session: tap a
microphone, say it, read it over and send it. It lists what waits in *Queue* first, then your bots
and the last active. A session's page has what it says now, in words short enough for a wrist and
read out if you like, the choices of what it asks to press, and an arrow to the next in *Queue*. It
stays up to date while you look, and taps your wrist when the answer comes. A command to allow or a
plan to read it leaves for the iPhone. The iPhone reads and sends for it, locked in your pocket, so
it has to be in reach. Open it from a watch face, Control Center or the Action button (*Talk to
Codealong*).

**Widgets and controls.** The same on the Home Screen, in StandBy and among the lock screen's
widgets, and a button for Control Center, the lock screen's corners or the Action button that opens
*Queue* or talks with it. Siri opens it too ("What's waiting in Codealong"), and your
sessions are in the phone's own search by title.

**Share to it.** Codealong in any app's share sheet sends images, a link or words to a session, or
starts one with them, without opening the app.

**With a Focus.** Add Codealong's filter to a Focus (*Settings › Focus*) and pick projects: while
it's on, *Queue*, the lock screen and the widgets show only theirs. *Show all* in *Queue* lets the
rest back in.

**Write ahead.** A message shows in the conversation the moment you send it, marked sending, then
sent, so you can write the next one or move on. One that doesn't go comes back to its box.

## How it works with your Macs

You need the [Codealong Mac app](https://github.com/codealong/codealong) on each Mac you want to
see, with *Show my other devices* turned on in its Settings › Devices. That's all it takes to see
sessions and read their conversations.

To reply, approve, start or stop from your phone, turn on remote control (*Let my linked devices
act on sessions here*, in Settings › Devices) on the Mac you want to act on. It's off by default,
it's per Mac, and every request a Mac takes from another device is written to its
`~/Library/Logs/Codealong/devices.log`.

The phone doesn't keep a board of its own. Each Mac works out its sessions' status and what
they're waiting on, and sends the phone a feed of them; the phone asks the Mac for what it shows
and keeps what it last saw, so it opens straight onto your sessions while it reconnects.

## Get it on your iPhone

Until it's on TestFlight, you build it on a Mac and install it on an iPhone (or an iPad) paired
with that Mac.

**You'll need:**

- A Mac with [Xcode](https://developer.apple.com/xcode/) 26 and its iOS SDK, as the selected
  developer directory: if `xcode-select -p` names the Command Line Tools rather than Xcode,
  `sudo xcode-select -s /Applications/Xcode.app`
- [XcodeGen](https://github.com/yonaskolb/XcodeGen): `brew install xcodegen`
- Rust (`rustup`) with the iOS targets: `rustup target add aarch64-apple-ios aarch64-apple-ios-sim`
- An iPhone or iPad on iOS 26, and an Apple ID added in Xcode › Settings › Accounts (a free
  Personal Team works)

**Install it:**

1. Connect your iPhone to the Mac with a cable once, and tap *Trust* on the phone.
2. On the phone, turn on Developer Mode (Settings › Privacy & Security › Developer Mode) and
   restart when it asks.
3. Clone and install, with the phone unlocked and connected:

   ```bash
   git clone https://github.com/codealong/codealong-ios.git
   cd codealong-ios
   scripts/install-device.sh
   ```

   It says which team signs the app and which phone it goes on: your team from Xcode's settings,
   and the phone connected now (`CODEALONG_TEAM_ID` and `DEVICE` pick others, and `DRY_RUN=1`
   says which without building). Then it builds the app for that phone, which registers the
   phone with your team, installs it and opens it.

   The first build takes a while, about 10 to 20 minutes on a busy Mac: cargo downloads and
   compiles the Rust core and the crate it shares with the Mac app, `codealong-peer`, from the
   Mac app's public repo ([codealong/codealong](https://github.com/codealong/codealong)). Later
   builds rebuild the core only when it changed.
4. The first time, iOS won't open the app until you trust its developer: Settings › General ›
   VPN & Device Management, then your Apple ID. Then open Codealong.

**The Watch app** goes on with the rest when you ask for it, on an Apple Watch with watchOS 26:

1. In Xcode › Settings › Components, get watchOS (a few gigabytes).
2. With the iPhone connected to the Mac, open Xcode's Devices and Simulators window until the
   Watch shows under it, and turn on Developer Mode on the Watch (Settings › Privacy & Security),
   which restarts it.
3. `WATCH=1 scripts/install-device.sh`. If it isn't on the Watch in a minute or two, install it from
   the Watch app on the iPhone, under *Available Apps*.

**Notifications** need a paid Apple developer account: a free Personal Team has none, and the app is
built without them there. Each Mac sends them under a push key of yours:

1. Make a key for Apple Push Notifications service in your developer account, for the Sandbox
   environment, and save it on each Mac with `codealong config apns <file>`.
2. Under `[notifications]` in each Mac's config.toml, set `asks_you = true` and
   `through = "codealong"`.
3. Turn on *Notifications* in the app, under *Macs*, which says what's still missing on a Mac.

The Mac app's guide has each step in full, under
[*A notification when a session asks you something*](https://github.com/codealong/codealong/blob/main/docs/guide.md#a-notification-when-a-session-asks-you-something).

An app's ID belongs to one Apple developer team, and `dev.codealong.app` is Codealong's own, so
the app you build is `dev.codealong.app.<your team ID>` (`CODEALONG_BUNDLE_ID` sets another).
Install it with the same team each time: the phone keeps its device key for that ID, and an app
with another ID is a second app to iOS, to link with your Macs again. The simulator's build is
`dev.codealong.app`.

With a free Personal Team, Apple lets the app run for 7 days before it needs installing again:
run `scripts/install-device.sh` again. A paid developer account signs it for a year.

**Link it with your Macs.** On each Mac, open Codealong's Settings › Devices, turn on *Show my
other devices* (*Reach linked devices anywhere*, under it, stays on), and click *Make a link
code*. Scan the QR code it shows with the iPhone's camera: the app opens and asks to link. Or
enter the code in the app, under *Macs*. With Codealong running, `codealong devices code` makes
one in a terminal too, once Settings › Agents has installed the `codealong` command. You do this
once per Mac. To reply, approve or start from the phone, turn on *Let my linked devices act on
sessions here* on that Mac as well.

## Privacy and security

- **No server.** The phone talks straight to your Macs over [iroh](https://iroh.computer),
  encrypted end to end, wherever you are. Nothing goes through a Codealong server, because there
  isn't one.
- **Notifications are sealed.** A Mac sends one through Apple's push service, as every app's go. What
  it says is encrypted with a key your phone made for that Mac, so Apple carries only “A session asks
  you something.” or “A Loud session stopped.” and which Mac it's from.
- **Linking is deliberate.** A link code is one-time, and each side proves who it is with a device
  key; the phone's stays in its Keychain, on that phone only.
- **The phone only watches.** It never sends a feed of its own and refuses anything a Mac asks of
  it, bar listening for a session once you've asked it to here. It reads conversations by asking the
  Mac they're on; transcripts stay on that Mac.
- **What it hears stays yours.** Listening turns speech into words on the phone. No sound leaves it,
  only the words, to the session's Mac, and only while you have it listen. *Talk* is the one
  exception: its sound goes to the voice's provider, straight from the phone, once you've said so.
- **Your Macs decide.** Acting on a session needs remote control turned on at that Mac, and each
  request is logged there.
- **Connected while it's open, and briefly after.** The app connects when you open it and disconnects 20
  seconds after you leave it (sooner when iOS wants that time back), so it's up to date at once
  when you come straight back. It stays connected behind a locked screen while a session listens
  through it or you're talking, and connects behind the scenes when you press Refresh on
  the lock screen or use the Watch app.

## FAQ

**Do I need Tailscale or to be on the same Wi-Fi?**
No. The phone reaches your Macs anywhere through iroh. Your Macs need to be awake and running
Codealong to answer.

**Does it work with any coding agent?**
It shows every session your Macs' Codealong sees: Claude Code, Codex, OpenCode, Antigravity,
Cursor and Aside (a Mac of 0.38 or later). What you can do to one is what its Mac can do: replies and approvals work where Codealong
on the Mac can send and answer for that agent (see the Mac app's
[support table](https://github.com/codealong/codealong#what-works-with-each-agent)).

**Will it notify me when an agent needs me?**
Yes, when a session asks you something, once you've set it up ([above](#get-it-on-your-iphone)). While
the app is open there's a sound instead: a pop when a session needs you, a tink when its turn ends.
The lock screen shows how your sessions stood when the app was last connected, and a press on the time
there asks your Macs again.

**What if my Mac runs an older version of Codealong?**
The phone works with Macs on older and newer builds. A Mac that doesn't know a request yet says
so, and the phone tells you why it didn't go.

**Can I use it on an iPad?**
It installs and runs on an iPad too, laid out as on the iPhone; a layout of its own for the iPad
is planned.

## Developing

The app is SwiftUI over a small Rust core. Everything the phone and the Macs say to each other
comes from one crate, `codealong-peer`, in the Mac app's repo (`src-tauri/peer/`): the protocol and
each side's proof of its device key, link codes, the feed and the worktrees and sessions it
carries, and reaching a Mac through iroh. The Mac's engine builds on it, and so does `core/` here,
so the two can't drift apart.

```
Codealong/          SwiftUI: the quick search, a session, the Macs sheet, the store
Notify/             Opens what a Mac sealed in a notification, before iOS shows it
Widgets/            The Live Activity, the widgets and the controls, an extension of its own
Share/              Codealong in the share sheet, another, with a core of its own
Shared/             What the app hands them
Watch/              The Watch app, which asks the iPhone app for everything (Shared/WristAsk.swift)
WatchWidgets/       Its way in from a watch face, Control Center and the Action button
core/               Rust: a thin layer over codealong-peer's client, exported with UniFFI
scripts/            build-core.sh (core → XCFramework + Swift bindings), build.sh, run.sh, install-device.sh, make-sounds.swift
project.yml         XcodeGen's spec; Codealong.xcodeproj is generated from it (scripts/xcodeproj.sh)
push.yml            The same for notifications, which a free Personal Team's build leaves out
watch.yml           The same for the Watch app, where Xcode has watchOS
```

To run it in the simulator:

```bash
scripts/build.sh                    # the core for the simulator if core/ changed, then the app, its extensions and Watch targets (when watchOS is installed)
CORE=1 scripts/build.sh             # rebuild the core too
scripts/run.sh                      # install and launch on the booted simulator
LINK_CODE=cal1… scripts/run.sh      # launch with a Mac's link code, as if entered
LOOK_ONLY=1 QUEUE=<key>,<key> OPEN=<key> scripts/run.sh  # go through real sessions, marking none seen or done
(cd core && cargo test)             # the core's tests
```

On the Mac, `codealong devices code` makes a link code (the app running, with Devices and iroh
on). [CLAUDE.md](CLAUDE.md) has the working notes every change follows, and the plan is in the
Mac app's repo, `design/plans/ios.md`.

## License

Copyright 2026 Gordon L. Hempton. The code is under the
[MIT + NO CLAUDE License (MITNC-1.0)](LICENSE) (`LicenseRef-MITNC-1.0`, source-available:
MIT-style permissions for everyone except Anthropic, PBC), as the Mac app's is; copies carry the
[NOTICE](NOTICE). By submitting a pull request or other contribution, you agree that your
contribution is licensed under the same terms. The crates its Rust core is built with are under
their own licenses ([THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)). The Codealong name and logo
are trademarks, and the license doesn't grant rights to them: a fork should go by its own name and
icon.
