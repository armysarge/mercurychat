# Planning changes

## Unreleased: setup guide

- **The setup guide has a "This computer" step**, after "How you operate": start MercuryChat when you sign in, start in the background, what closing the window does, the daily check for updates, and app sounds with the speaker and volume. It comes after the sound card step, so the radio's own devices are left out of the speaker list. Like the other steps it can be skipped, and Settings lists it with the skipped steps.
- **Choose the language on the guide's first page**, so the rest of the setup reads in it. It is the same choice as Settings → Appearance.

## Unreleased: checks

- **Checked in Firefox, Chrome and Edge: a web page can't drive the radio or the modem.** A page sent radio and modem commands to MercuryChat's built-in radio control and to the bundled Mercury, and tried to open Mercury's web connection. The requests arrived, were turned away, and nothing changed. The bundled Hamlib `rigctld` wasn't changed by these browsers either, but it still has no guard of its own, so the advice in the 0.5.0-beta.1 notes stands.

## 0.5.0-beta.3 — 12 December 2026

Its release notes were these sections.

### fixes from the bug audit

- **Send can no longer queue a message twice.** A double click on Send, or Ctrl+Enter held down, sent the same message two or more times.
- **A radio file that can key but not unkey is refused.** A CAT radio file with a PTT on command and no PTT off command could key the radio with no way to stop it, not even the transmit time limit. Such a radio is now skipped when the file is read, with the reason.
- **Mercury dropping out while transmitting no longer blocks the radio.** MercuryChat kept treating Mercury as keyed, so every frequency change was refused "while transmitting" until Mercury next keyed. Your radio's own PTT reading still guards it.
- **A QSY that can't tune back gives up after a minute** and asks you to tune back by hand. Before, it could stay "moving" and block tuning until a station called.
- **Leaving a station during a link** (choosing another one, saving its profile or quitting) now closes that session's record, and marks messages still waiting for a receipt as uncertain.
- **A file sent while the link is ending is refused** with "the link is ending", instead of being dropped without a word.
- **When rigctld goes away**, a frequency or mode change in progress now fails at once, instead of holding a call for a few seconds first.
- **The built-in CAT server keeps accepting connections** after a failed one, so Mercury can always reconnect to it.
- **Signal reports may be signed.** RST sent and received now take reports such as `-5` or `+2`, not only `59` or `599`.
- **Emptying a field in a QSO record clears it.** Before, the record said "saved" and then showed the old value again.
- **Choosing another station starts its chat and broadcasts afresh.** The last station's unread counts, open conversation, draft and broadcast results no longer stay on screen.
- **PSK Reporter never sends a spot under the wrong station.** Spots heard as one station that were still waiting to go are dropped when you choose another.
- **The built-in Mercury starts when its settings file isn't UTF-8.** Mercury on Windows can save a sound card name in the Windows code page, which stopped every start with "cannot write mercury.ini". That file is now kept byte for byte.
- **A double click on Save adds a macro once.**
- **If the radio refuses the PTT off sent when its link comes back**, the activity log now says so and asks you to unkey it by hand. Before, the refusal was dropped.
- **Disconnect during a file transfer cancels the file properly.** Before, the link closed under it and the other station was left with part of the file. Now both stations mark it "cancelled", and nothing partial is kept. A note under Disconnect says so while a file is on its way.
- **Abort stops at once.** Chat or file data already queued is no longer written to Mercury after the abort.
- **"Install now" and installing at quit can't be overtaken by a call.** Once the station is found idle, calls, CQs, broadcasts and Tune are refused with "an update is being installed" until the installer starts. If it doesn't start, they work again.
- **Smaller fixes from the audit:**
  - A file name offered by another station can no longer hold line breaks or escape codes; a file of 0 bytes is refused with "the file is empty"; a transparent picture shrinks onto white, not black.
  - An offer that reuses the id of one of your own sends is refused.
  - A reaction you changed that never went out goes back to the one the other station has, instead of vanishing, when the link ends.
  - The other station's SNR report goes into RST received as `-03` or `+08`, as digital logs write it, not "-3 dB".
  - An empty message keeps its line in an exported conversation.
  - A silent broadcast no longer cancels the send gap of the beacon before it.
  - With the frequency offset, a frequency above 60 MHz on the radio's dial is refused. CAT frequencies go to the nearest step, not always down; a CAT file with a read step of 0 is refused.
  - When two programs keyed the radio through the built-in CAT server, the radio stays keyed until both have left.
  - A broadcast Mercury doesn't take within 10 seconds fails instead of waiting for ever. A disconnect or abort is never lost when Mercury's queue is full.
  - Tune's stop is tried again if the modem was too busy to take it. Audio devices chosen during a link are applied once the station is idle.
  - A managed rigctld waits for the built-in CAT engine to close the radio's port. Rig settings that can't be read are kept as a copy before the next save replaces them.
  - The built-in port suggestion no longer needs MercuryChat's own rigctld port to be free.
  - Your station's private key is wiped from memory once MercuryChat has used it.
  - A link that ends while a received file is being checked no longer leaves a stray temporary file behind.
  - If Mercury doesn't take the PTT setting, the second try goes 10 seconds later, then the activity log says it gave up. Before, both waited for Mercury to reconnect.
  - The window: the map says "Choose a day" when the date is cleared; search results go on a station switch; the frequency test refuses an empty box; leaving Rig settings stops a PTT test; Escape no longer hides a file send's failure; the open row in Heard Stations keeps its border when the station is heard again; a missed PTT off no longer mutes app sounds after a reconnect; the spectrum's on/off can no longer drift. The "Call?" question closes when a link starts, for example when another station calls you. The tour no longer says Call asks first when asking is off.

### updates

- **MercuryChat looks for a new version once a day**, on by default. Turn it off, or press **Check now**, under the new **Settings → Updates**. The request goes to GitHub and carries nothing about you or your station. About now says what MercuryChat sends by itself: this check and PSK Reporter.
- **On Windows**, a new version is downloaded and checked against the project's signing key. A notice then offers **Install now**, and it also installs when you quit MercuryChat. Either way it installs only while your station is idle: not during a call or a link, while something waits to be sent, while tuning or transmitting, or with a beacon due within 5 minutes. Install now says which of these is in the way. After Install now, MercuryChat restarts by itself. A slow connection is fine: the download may take up to 30 minutes. If the installer can't start once MercuryChat has stopped its radio control, MercuryChat says so and asks you to restart it.
- **On Linux** (the `.deb` and Arch packages), a notice says a new version is out, with a button to its release page.
- **Updating from 0.5.0-beta.2 or older:** those versions can't update themselves, so install this one by hand, once.
- Not tested yet: the whole Windows self-install. It needs a published, signed release, and the first such release will prove it. The check, a slow (35 s) download, the signature check and the refusal during a link were tried in the lab with a throwaway key.

### tour and settings fixes

- **Ask before calling:** Call, in a chat or a station's menu, now asks "Call SIM1? This transmits and starts a link." first, and Ping asks too. Cancel sends nothing. Tick **Don't ask again** to stop the question, or turn it back on under **Settings → Chat**. Picking a station in the Heard list still only opens its chat.
- **Settings → Chat:** spell check, "is typing", ask before calling and I'm away have their own tab; they were under Appearance. The auto-away minutes now line up with the other settings.
- **Heard Stations:** hovering a station outlines its row once; the station's button inside no longer gets a second border.
- **The tour:**
  - Broadcast now comes before Beacons.
  - New steps for switching stations (profiles), the modem's state at the top right, encryption, the QSO record panel and Settings.
  - The Heard list is one step; it says that picking a station only opens its chat.
  - Each step's card now waits until the highlight has reached its control. Before, it could show while the highlight was still on the last step, so a step seemed to show twice.

## 0.5.0-beta.2 — 9 December 2026

Its release notes were these sections.

### chat extras

- **Ping (get report):** "Ping SIM1 (get report)" in a station's menu makes a short call, asks how they hear you, and hangs up. The Heard row and the activity log then say "they hear you at −3 dB · you hear them at +2 dB" (or "no answer", "no report"). It is allowed whenever a call is, and stops after 90 seconds at most. The station you ping gets no QSO record and no incoming-call notice, only a line in its activity log.
- **"Is typing":** when you start a message, a linked station sees that you are typing. It goes once per message, and not while something is still being sent or the link is weak. Turn it off under **Settings → Chat**.
- **Reactions:** 👍 😄 🙏 👋 😎 under any message, during a link. Choosing the same one again takes it back. A reaction that hasn't gone out when the link ends is dropped.
- **I'm away:** turn it on in the station panel; a badge shows in the header. A station that links to you gets your away message once (set it under **Settings → Chat**, up to 120 characters), and calls are answered as before. Auto-away after a number of minutes without keyboard or mouse input is off by default, and ends at the next input.
- **Both stations need this version.** Older MercuryChat stations get none of the extras, and a ping to them looks like a short chat there.
- Not tested on the air.

### start with the computer and the tray

- **Settings → This computer** has three new settings, all off by default:
  - **Start MercuryChat when I sign in.**
  - **Start in the background:** after starting with your computer, MercuryChat stays in the tray with no window. The window still opens when something needs you: first-time setup, or a start-up error.
  - **When I close the window:** Quit MercuryChat (as before), or Keep it running in the tray. In the tray your station keeps listening and sends its scheduled beacons, and notifications still come through. The first time, a notification says it is still running.
- **Starting by itself is safe:** it never keys the radio and never turns on answering calls.
- **A tray icon** shows while MercuryChat runs. Its tooltip names your station and what it is doing. Click it to bring the window back; its menu has Show and Quit.
- **Starting MercuryChat again** brings back the copy that is already running, instead of saying the data folder is in use.
- **Linux:** the tray needs `libayatana-appindicator3`, which the `.deb` and Arch packages now depend on. GNOME shows tray icons only with the AppIndicator extension; without it, start MercuryChat again to bring its window back.
- Not tested yet: the second start and the sign-in start on an installed build, and anything on Linux.

### dependencies

- **vue-i18n 11.4.20 → 11.4.25**, for GHSA-786j-gfwp-vhm5 (its `escapeParameter` sanitizer could leave HTML elements open on a page rendered on a server). MercuryChat renders no pages on a server and doesn't turn on `escapeParameter`, so it wasn't exposed; the update clears the 3 Dependabot alerts.

### app tour

- **A quick tour of the main controls:** your station and frequency, Answering calls, Call CQ, Beacons, Broadcast, the On air list, the Heard list, calling and sending messages, Chats, the map and the rest of the menu. A spotlight moves from control to control with a line or two about each, and Back, Next and Skip tour (or the arrow keys and Escape).
- **Offered once** when your station is set up and idle: after first setup, or after updating for a station you already have. It's always under **Settings → About → Take the tour**.
- **Nothing is sent during the tour:** it only points, and the controls behind it can't be pressed. If a call starts, the tour closes and shows the call. Otherwise it puts you back where you were when it ends.
- In English, Spanish, French and Brazilian Portuguese. With reduced motion set in your system, the spotlight jumps instead of gliding.

### station ID

- **When a link ends, MercuryChat sends your callsign** as a short broadcast, `DE <yourcall>`, that any Mercury station can read, even with encryption on. The station that hung up goes first, the other about 10 seconds later. It waits for a clear channel like everything else, and gives up after 2 minutes; the activity log says so if it does.
- **Mercury identifies only the calling station**, once, in its call, and the station that answers not at all. So 9 minutes into a link a notice says your callsign has not gone out, with **End and identify**.
- **A heard ID updates that station in the Heard list**, which has an ID filter.
- We asked Mercury to identify during a link: Rhizomatica/mercury#754.
- Not tested on the air.

### listen before transmit

- **MercuryChat waits for a clear channel before it transmits.** A call, a CQ, Beacon now, a broadcast message, a QSY suggestion and Tune now wait until the channel has been clear for 3 seconds, as Mercury's busy detector hears it (Listen before transmit in the modem settings, on by default). Before, only the automatic beacon listened, and for at most 10 seconds; everything else keyed at once, over whoever was already on the channel.
- **While something waits,** "Waiting for a clear channel: CQ, 0:12" shows under the header with **Send now** and **Cancel**. One thing waits at a time, and it gives up after 2 minutes ("not sent: the channel stayed busy for 2 minutes"). A waiting call shows as Calling, and Tune's button reads Waiting.
- **The automatic beacon** waits for a whole minute of clear channel, also counted from your own last transmission, so it does not land on the answers to your CQ. It never gives up.
- **Ignore busy for 2 hours,** in the On air panel and the Beacons box, is for a channel where plain noise reads as busy. It changes only MercuryChat's waiting, not Mercury's detector, and it ends after 2 hours, when you switch station profile, when Listen before transmit is turned off, and when MercuryChat restarts. If noise reads as busy, a receive filter of 2.4 kHz or wider may help.
- With Listen before transmit off, the channel shows **Off**.
- Not tested on the air.

### time between broadcasts

- **One CQ, one broadcast message and one QSY suggestion a minute,** each on its own clock, so a CQ does not hold a message back. Before, nothing stopped them being sent again and again by hand.
- **No two beacons closer than the beacon interval, Beacon now included.** Beacon now restarts the schedule: the next automatic beacon comes an interval after it.
- **The beacon interval is 15 to 60 minutes, default 30** (it was 5 to 60, default 10). An interval of 5 or 10 minutes is raised to 15. The random spread only adds now, up to 15%, so the interval is the least time between two beacons.
- **The buttons count down** while they wait ("Call CQ 0:42"), and a send that comes too soon is refused with the time left. One that was refused, cancelled or never transmitted does not count.
- Calls and Tune are not limited. The times start again from nothing when MercuryChat restarts.
- Not tested on the air.

### Mercury recovery and callsigns

- **A command Mercury never answers** no longer leaves the modem refusing calls, CQs and Tune until the connection happens to close: MercuryChat connects to Mercury again at once. A hang-up that could not get through (Disconnect or Abort during a session) now ends the link on both sides, instead of doing nothing.
- **A mode change sent during a session,** which Mercury turns down, no longer makes MercuryChat refuse every later command.
- **Callsigns with a `/`:** Mercury cannot place a call or send a CQ with one (a callsign there is A–Z, 0–9 and `-`, at most 14 characters, or 15 for a CQ). The call or CQ now fails saying why, and the setup forms warn while you type.
- **A CQ that timed out** is reported as possibly sent, not as refused.
- **Smaller fixes:** the activity log no longer says PENDING means "a transmission is queued"; a received file named like a Windows device (`COM¹`, `CONIN$`) gets a `_` in front, as `CON` already did.

### frequency suggestions

- **The starting frequencies keep clear of the busy digital spots.** They no longer sit on the dial frequencies WSJT-X uses for FT8, FT4, JT65, JT9 and WSPR, or on the FT8 DXpedition spot on 20 m: 40 m (regions 1 and 3) moved to 7.042, 20 m to 14.085, 15 m to 21.085 and 12 m to 24.928. **17 m has no suggestion**, because its digital segment is full of those spots. They are still drafts from the IARU band plans, not official, and still editable. The "(suggested)" in their names and the "suggested" badge are gone. A list you already have keeps its old entries; delete them and use Restore suggested to get the new ones.

## 0.5.0-beta.1 — 6 December 2026 (the first published beta)

Its release notes were these sections.

### encryption

- **Chats and files can be encrypted**, by the Mercury modem itself, between two stations that hold each other's public key. It is off unless you turn it on. In most countries amateur radio rules forbid encrypting what you transmit: MercuryChat says so, asks you to acknowledge it, and lawful use is your responsibility.
- **Settings → Encryption:** make a key for your station, save the public half as `<CALLSIGN>.pub` and give it to the other operator; add theirs and compare the fingerprint with them. The trusted list is shared by all your station profiles.
- **The switch** is in the window header, per station profile. An encrypted link shows a lock. If a link comes up **unencrypted** while the switch is on, your messages, files and station details are held until you choose "Send unencrypted" or disconnect. A wrong key makes the call fail.
- **CQ, beacons and broadcasts keep working and are always sent in the clear**, and say so while the switch is on.
- **Your own Mercury** needs to be 1.9.27 or newer: an older one is no longer asked to answer or place calls. Its keys are set up in its own settings, not yet in MercuryChat.
- The passphrase key of earlier builds is gone, and what it stored is deleted.

### Mercury 1.9.27

- **The built-in modem is Mercury 1.9.27.** It connects only to Mercury 1.9.27: **a station running 1.9.26 or older cannot connect**, in either direction, so the stations you talk to need 1.9.27 too. Broadcasts, beacons and CQ lists are not affected by that.
- **Map:** lines join your station to each pin, solid for stations you have worked and dashed for stations you have only heard.

### writing messages

- **Spell check:** the message box underlines misspelled words in the app’s language, using the computer’s own dictionary (Settings → Appearance → Writing messages; on by default; nothing is sent anywhere).
- **Emoji:** a picker beside the message box inserts at the cursor. An emoji costs 4 or more bytes, which the byte counter shows.
- **Delivered sound:** a short chime when the other station acknowledges your message (Settings → Notifications → Sound; on by default).

### map and PSK Reporter

- **Map:** a new page shows the stations you have heard and contacted as pins with their callsigns, on a world outline drawn in your theme's colours, with the Maidenhead grid (fields far out, squares when you zoom in). A pin is placed at the centre of the locator the station gave; your own station is shown too. Pick a day (it starts on today, UTC) and show that day, or 7 or 30 days up to it. The outline is built in, so the map works with no internet and fetches nothing. Stations that gave no locator are listed under the map.
- **PSK Reporter (on by default):** MercuryChat reports the stations it hears to PSK Reporter (pskreporter.info), a public map of who hears whom: each callsign with its locator, frequency, signal strength and time, plus your own callsign and locator, at most once every 5 minutes. It needs your grid locator and a frequency read from your radio; the simulator is never reported. **This is the one thing MercuryChat sends over the internet by itself.** The setup guide's Station step says so and has the switch; Settings → Station has it too, with the state of the last report.

### first-run fixes

- **Operate:** Broadcast and Beacons are greyed out, with the reason, when Mercury is not connected (Call CQ already was). The beacon box is gone from the Session panel; beacons are set under Settings → Beacons and from the Beacons button.
- **A radio that is off** is no longer reported as a "modem fault": the message now says the radio did not answer and asks whether it is switched on and connected. Error banners for a station that could not start have a **Retry** button.
- **Audio settings** can be chosen while Mercury is not connected (built-in Mercury): the choice is kept and sent when Mercury connects.
- **Setup guide:** the QSY schedule is no longer in it, and the tour is no longer a step: the last page offers a look around instead. What you typed in the guide (callsign, name, locator) now fills the forms in Settings, and a station that already existed no longer keeps empty name and locator fields.
- **Settings:** "Use the free set" no longer fails on an empty callsign (the callsign is filled in); "Share with other stations" is two columns; Notifications and Sound sit side by side and wrap on a narrow window; the switches line up on the right; Station information limits show characters, not bytes.
- **Spectrum and waterfall** show empty panels with the reason when Mercury's spectrum link is down.
- **Start-up:** the splash window is painted in the theme's colour before the page loads, instead of a white block.

### pre-beta audit fixes

- **Web pages can no longer drive the modem or MercuryChat's own radio control.** A page open in your browser could send a request to port 4532 (the radio), 8100 or 8300 (Mercury) on your PC, and the lines inside it were run as commands: it could retune or key the radio. The built-in radio (CAT) control and the bundled Mercury now close such a connection before anything runs. **Hamlib's `rigctld` (the bundled one, and your own) does not yet turn such requests away.** Hamlib has been told, and MercuryChat will take their fix when it is released. Until then, if you control your radio through `rigctld`, close web pages you do not trust while you transmit, or use the built-in radio control, which is protected. The same applies to your own Mercury ("existing modem"): our protection covers only the Mercury we ship. Checked against Mercury with Chrome and Edge on Windows; Firefox was not tested.
- **Linux:** the data folder (chats, log, the station's email address) is now readable only by you, also when it already existed.
- **Heard list:** updating one station no longer sums up every station, and records older than 30 days are now removed once a day while the app runs, not only when a station opens. The heard list and the latest broadcasts on screen drop them at the same time.
- **Built-in modem:** every shipped file, libraries included, is checked before Mercury or rigctld is started.
- **Files:** a received file can no longer be saved over one that appeared under the same name at the last moment. Only the newest 20 automatically refused offers stay listed.
- **A crash was removed:** a long error text in another script could stop the app while it was being shortened.
- **GitHub builds** have read-only access and run actions pinned to exact commits.
- Still open: two moderate `npm audit` warnings in a development tool.

### latest broadcasts

- **Latest broadcasts on Operate:** the idle screen lists the last 10 general broadcasts heard, with callsign, date and time (UTC), S/N and the start of the message. A row opens the full details. CQ calls and beacons stay in the Heard list. The Broadcasts page shows the same list as its "Heard" column.
- **The Broadcast button now sends a general broadcast**, `YOURCALL: message`, instead of a beacon. **Older copies of MercuryChat do not show these messages**: they log them as another program's broadcast. Other programs that send or read `CALL: message` text interoperate. The message is still up to 40 bytes, and less where the listen mode carries less with your callsign. A station whose callsign has no letter and digit cannot use it.
- **S/N** comes from Mercury's monitor report, which names no sender, so it is matched to a message by arrival time. It is left blank (—) when that is not certain, for example when two broadcasts arrive within a couple of seconds. A wrong match is still possible if a report is lost.
- The callsign shown is what the message says; nothing verifies it.
- The station database gains a table (migration 11), backed up first as usual. Broadcasts are kept 30 days, like heard stations.
- **A broadcast the modem never keyed can no longer go out later.** If a call or a session began before a beacon, a QSY suggestion or a message was transmitted, it could stay on the connection to Mercury and be sent afterwards. The connection is now reset in that case and opened again once the modem is idle. Beacon schedule and settings are untouched.
- Not tested on the air.
- **Built-in CAT control now sends the radio its stop command after 60 seconds of transmitting** (without checking that the radio obeyed), warns you, and refuses to transmit again until the keying program sends a stop or disconnects. It also sends the radio its stop command each time it starts, and a stop still failing when the rig settings are saved goes on being tried. The limit cannot help if the computer freezes or sleeps, or MercuryChat crashes. A bundle build now fails if its Mercury could transmit a round or a frame for over 40 seconds, or tune for over 60. Not tried on a real radio.

## 0.11 — 24 November 2026 (M5 packaging and beta, 0.5.0-beta.1)

- Built M5 on branch `m5`. **Built-in modem:** MercuryChat ships its own Mercury and Hamlib rigctld and runs them itself. Their private `mercury.ini` binds 127.0.0.1 and lets no web page drive the modem, ports are checked before start (a taken port is named, never adopted), and both programs are tied to the app's life: none is left behind, even after a crash.
- **Always the latest modem in a release:** release builds take the newest Mercury and Hamlib releases (`build-bundle.sh --latest`); the lab uses pins (Hamlib 4.7.2, Mercury 1.9.25 33efac4 + 0001 + 0002). Every shipped program is checked at start against a SHA-256 manifest compiled into the app, and their versions are shown next to every mention of Mercury and Hamlib.
- **My own Mercury:** a profile can still use an existing Mercury, with "Check the connection" per endpoint. Release builds leave out the simulator.
- **First-run wizard:** welcome, station, modem, audio (a receive check and "Key the radio for 3 s"), rig (serial ports listed from the system, a read-only CAT test), how you operate, a tour and done. It resumes after a restart, every step but three can be skipped and revisited from Settings, and the new station stays in Receive only until "How you operate" is passed.
- **Exports:** the logbook as ADIF 3.1.4 (mode DYNAMIC, with an application field MERCURY; checked by a Log4OM-ready sample) or CSV, and a conversation as text.
- **Diagnostics file:** a zip of the app's logs, the last crash report, Mercury's and rigctld's log tails, the versions and the settings without email or passwords, listed before it is saved. Never a message, a file or the database.
- **Operate, after the owner's design canvas:** a station pill in the header (callsign, frequency, band, mode and bandwidth) opens the station panel, which replaces the strip under the header; a status pill says where the modem is; an idle station home (dial, bands, spectrum, CQ and Beacon cards); round initials avatars; messenger bubbles.
- **Packages:** a per-user Windows installer, a `.deb` (`mercury-chat`) for Ubuntu 22.04/24.04 and Debian 12, and an Arch package (`mercurychat`), each with the modem; `mercurychat --version` reports the versions and the modem check headless. Each release carries `THIRD-PARTY.md`, the GPL-3.0 `LICENSE`, the source of MercuryChat, the patched Mercury and Hamlib, and `SHA256SUMS`. Settings → About → Licences lists every component.
- **Accessibility:** a new window check covers Tab order, accessible names, AA contrast in both themes and 150 %/200 % zoom. It found an empty button on the wizard and window controls pushed off the header at 150 %; both are fixed.
- **After the owner's review (24 November):**
  - **Built-in radio control:** a new Frequency control that talks to the radio's serial port itself with its own commands, so Hamlib is not needed. It ships with the Icom IC-7300, Yaesu FT-991A and Kenwood TS-590S/SG, and Settings → Rig can import a CAT commands file (the common table layout, or MercuryChat's own). It serves Mercury and the app as a rigctld; a mode is reported only once it has been set, and anything the radio cannot do is an error, never made-up data. Not yet tried on a real radio (M6).
  - **Broadcasts:** a Broadcast menu in the header (Call CQ, Beacon now, and a short message of up to 40 bytes to all stations, sent as a beacon's status line), and a Broadcasts page that lists what this station sent and the messages heard from others. No broadcast is ever confirmed as received.
  - **Wizard and Settings:** the sound system is detected (Mercury's own device list, nothing started), the input channel is under Advanced, the radio test is in the rig step, and the wizard asks only for the bare basics. The busy detector ("listen before transmit") is on by default with a switch in Settings → Modem. The largest incoming file is a 256 MiB memory guard, and the receiver sets the real limit.
  - **Chats and Heard:** no initials circles, the filters are one segmented control, SNR is shown with its sign (SNR +3.5 dB), Heard starts empty at every start (earlier stations stay on record), a station menu on every row, and a Disconnect button (Abort only appears while a disconnect is stuck).
  - **Log4OM:** the ADIF mode is a setting (default DYNAMIC), and a QSO with no band or frequency is flagged before export.
- **Checks:**
  - clean installs (install, the modem runs, headless version, manifest, upgrade keeps data) pass on Ubuntu 22.04, Ubuntu 24.04, Debian 12 and Arch;
  - the contract suite on the bundle's own Mercury: 42 passed;
  - the window checks: wizard 22, Operate 31, a11y 88, m5-ui 7, responsive 18, m4 7, m3c 7, m3 36.
- Still open: the Windows installer in Windows Sandbox (the owner), the wizard, CAT and PTT through the built-in rigctld and a session on a real radio (M6), a Log4OM import of the sample, a screen reader, CachyOS, the security and optimization audit before the beta is published, and the version scheme (`0.5.0-beta.1` sorts after `0.5.0` as a `.deb`). Details: docs/M5-progress.md.

## 0.10 — 23 November 2026 (M4 files)

- Built M4 on branch `m4`. **Files in a session (FIL-01…05):** send a file with "Send file" or by dropping it on the conversation; the other station accepts, declines or asks for more time within 2 minutes. Each file has a card in the conversation, and the new Files view lists them all. A received file is never opened by MercuryChat: "Show in folder" only shows where it is.
- **As few bytes as possible:** photos (JPEG, PNG, WebP, single-frame GIF) are shrunk before sending, medium (640 px) by default, with their metadata (GPS included) removed. Every file is then compressed with zstd when that makes it smaller, and unpacked on arrival, with a limit that stops a decompression bomb. The send dialog shows the size, the size on the air and an airtime estimate before anything is sent.
- **Chat stays first:** file data waiting in the modem is limited by airtime (about 12 s), measured from Mercury's `BUFFER` reports. At BW500 on real Mercury, a chat sent mid-file got its receipt in **9.7 s**; M0 measured 162 s.
- **Never wrong, never half:** the received file has the sender's SHA-256 or it is not saved. Truncated, mismatched, disk-full, cancelled, declined and interrupted files never show as complete, after a restart included. A remote name can't leave the receive folder or overwrite a file. Free space is checked before accepting.
- **Settings → Files:** the largest incoming file (1 KiB to 1 MiB, **64 KiB** by default), the receive folder, and the photo size a send starts at.
- **MCH/1 minor 2:** capability `file/2`, with the offer's `encoding` and `wire_size`, and golden vectors. An older peer sees "not supported by this station" and never gets a file frame.
- **Mercury 1.9.25** (33efac4) is the new pin, with patches 0001 and 0002 rebased (upstream took neither as written). Two listen-mode frame sizes changed in 1.9.25. The capacity tables were updated, and the lab now fails if a pin changes them again.
- **The eight M3c minors are fixed:**
  - an over-wide passband is declined;
  - a fallback with no known frequency asks for a return by hand;
  - an agreed QSY that never disconnects is abandoned after 30 s;
  - tuning and beacons wait while a QSY owns the rig;
  - an unsolicited answer fills only the email;
  - a `pending` decline has its own notice;
  - two doc comments were moved.
- **Checks:**
  - the contract suite on real Mercury 1.9.25: 34 PASS and 1 SKIP;
  - the rig lab `m3c`: 5 of 5;
  - the window checks `m4-ui-check.mjs` and `m3c-ui-check.mjs`: 7 of 7 each.
- Still open: files on air with a real radio (the owner, in M6, with an IC-7300), the real throughput behind the airtime estimate, and the system file picker (the checks drop files instead). Details: docs/M4-progress.md.

## 0.9 — 22 November 2026 (M3c operator extras)

- Built M3c on branch `m3c`. **Mercury contract suite** (`crates/mercury-contract`): every Mercury behaviour MercuryChat relies on, written once. It runs against the fake in `check.sh`, and against real Mercury with `lab/docker/contract/check-mercury.sh`, both at the pin (f77adfb + 0001 + 0002) and at upstream `mercuryv2` (`--latest`).
- **MCH/1 minor 1:** capabilities `qsy/1` and `info/1`, with frames 0x30/0x31 (QSY) and 0x40/0x41 (information) and golden vectors. A new frame is sent only when both sides negotiated it, so an M3b peer chats as before and sees the new controls as "not supported by this station".
- **QSY during a session (D16):** propose 1–5 frequencies from the list. The peer accepts or declines. Each station checks its own rig before anything is committed. The caller disconnects, both rigs are set to the candidate minus their own offset once Mercury is idle and unkeyed, and the caller re-calls; the re-call's QSO record links to the first. If the re-call fails within 120 s, both go back to the original frequency. A station without a rig link can still accept and is shown "Tune to … now".
- **Before a connection:** the QSY button on a heard station sends an addressed MCB/1 kind 3 through the CQ gate. Only the addressee is shown it, with "Tune and listen".
- **Information requests (D17):** "Request SNR" and "Request station info" fill the QSO card, marked "peer report". The fields shared are chosen per profile (name, QTH and locator by default). The email never goes in an answer, only through "Send my email" after a confirmation.
- **Extended beacon (D17):** name, QTH and a status line of up to 40 bytes, as MCB/1 kind 2. Settings → Beacon shows the bytes left at the listen mode, and refuses a beacon that would not fit. A receiver that doesn't know a kind counts it as unsupported, not malformed.
- **Quick messages:** a macro marked "quick" is listed first in the composer's menu.
- **Compatibility:** M3a and M3b receivers count MCB/1 kinds 2 and 3 as **malformed** broadcasts. They predate the "unknown kind is unsupported" rule. They show no station for them and no error, and their malformed counter rises.
- **Rig lab** (`run-rig-lab-checks.sh m3c`, two MercuryChat instances and two patched Mercury modems with Hamlib dummy rigs, no RF): 5 of 5 checks pass:
  - QSY end to end with per-station offsets;
  - the fallback;
  - a failed rig gate declining without a disconnect;
  - SNR and station info with no email;
  - kinds 2 and 3 over the broadcast plane.
- Still open: a real transceiver, the Raspberry Pi smoke test, and on-air timing of the QSY windows. Details: docs/M3c-progress.md.

## 0.8 — 18 November 2026 (M3b rig control)

- Built M3b on branch `m3b`. **Connect-only:** MercuryChat is a second client of the rigctld the operator runs; Mercury keys PTT through the same rigctld (Hamlib model 2). A link test in Settings checks each step (connect, capabilities, frequency, mode, PTT read-back, Mercury's PTT owner) using reads only, and explains rigctld's `RPRT -11` (start it with `-P`). A Mercury with its own CAT connection is refused as a second owner, with the reason.
- **The station strip is the rig panel:** digit tuning (click a digit, scroll or use the arrows, or type), band and mode chips, a frequency-list dropdown, the passband, Tune (first-use confirmation, a 30 s stop), and a popover for VFO/split, RF power and meters. Controls the rig cannot do are hidden. Every change is refused while busy, with the reason shown inline.
- **PTT safety:** MercuryChat never sends `T 1`. After the rig link returns it sends at most one `T 0`, never while Mercury reports PTT on. PTT is cross-checked against Mercury's own PTT events; a contradiction must persist for the whole window before it is a fault, because Mercury unkeys the rig just before it reports PTT off. When PTT cannot be read, only Tune and transmitting actions are refused.
- **Frequency list** shared by every station, with suggested entries per IARU region (drafted, marked for review before release), per-band TX levels per profile, and an optional time-of-day QSY schedule that never runs during a session. Settings is now in tabs (Station, Profiles, Rig, Notifications, Appearance, About), and the chosen tab is remembered.
- The simulator gets a fake rig, so the app and the screenshots show rig control without hardware.
- **Rig lab** (the headless service against two patched Mercury modems keying a Hamlib dummy rig in Docker, no RF): 9 of 9 checks pass. It found one bug, fixed with a test: the PTT cross-check faulted when Mercury unkeyed the rig about 100 ms before its PTT OFF event.
- Still open: the Raspberry Pi smoke test, a real rig on a real serial port, and a review of the suggested frequencies against the current IARU band plans. Next: M3c, operator extras. Details: docs/M3b-progress.md.

## 0.7 — 17 November 2026 (M3a discovery and operator tools)

- Built M3a on branch `m3a`. **Discovery:** the heard list, kept from CQs, MCB/1 beacons and sessions, shows where each SNR, frequency and offset came from, with favourites and a 30-day retention. Malformed and foreign broadcasts are counted, never shown as stations. **CQ and Beacon now** go through an idle-only, capacity-limited broadcast gate, and the result is "transmitted", never "delivered". **Periodic beacons** are off by default and jittered. They are suppressed during calls, sessions, draining, faults and a busy channel, never replayed in a burst, and never re-armed by a restart or recovery.
- Listening is on by default after attach and recovery, with a Receive only switch. Receive only chosen during a session waits for the session to end, because Mercury drops a live link without telling the peer.
- **Telemetry** comes from Mercury's WebSocket. Missing values read "unavailable", never 0, and losing telemetry never ends a session. The **spectrum and waterfall** are optional, collapsed by default, and forwarded at most 5 frames a second, only while shown.
- **Operator tools:** a draft QSO record for every session, edited on a QSO card and kept in a new Logbook (finalise locks a record). Station information and local macros are expanded into the draft, never sent by themselves; the email address goes in only by an explicit "Insert email". There is history search by text or callsign, and inline transcript rows for a session's end (a QSO summary) and for each CQ or beacon transmitted.
- **Window:** the Operate station strip (a seven-segment frequency read-out in DSEG7, band, mode, bandwidth and actions), the Heard tab, telemetry, beacon and activity panels, and an About page ("Founded by ZS6SHZ", licence, credits). About's links open in the system browser, and the app never looks online by itself. Optional **desktop notifications** are off for Virtual Audio Lab stations and support quiet hours. Also: the UI localised in English, Spanish, Portuguese and French (es, pt-BR and fr are machine drafts), theme presets and custom themes, a start-up splash, and remembered window placement.
- **Real-Mercury lab** (two Mercury modems over VB-Audio cables, PTT none) found five modem-behaviour issues. All five were fixed in the app with tests:
  - the CQ/MONITOR line order;
  - LISTEN OFF on a live link;
  - a silently held broadcast port;
  - an SNR shown before any decode;
  - stale beacons sent once a held port frees.
  A Mercury-side fix for the last one went upstream as Rhizomatica/mercury#588. The Hamlib reopen fix (#571) is now merged upstream, so lab builds use upstream `f77adfb7` plus the two still-open patches #565 and #566.
- Still open: the Raspberry Pi smoke test (it gates the exits of M1, M2 and M3a's Pi row), real OS notification toasts checked by a person, and the waterfall drawing real spectra on a release build. Next: M3b, rig control. Details: docs/M3-progress.md.

## 0.6 — 15 November 2026 (M2 connected messaging)

- Built M2 on branch `m2-chat`: one modem task per station that owns Mercury; explicit listening that is off after every start and recovery (RF-02); calls with cancel, disconnect (drain) and abort; MCH/1 negotiation that names a non-MercuryChat peer instead of failing silently; a durable outbox with per-peer quotas, drafts and paged history; end-to-end receipts only after the receiver has stored the message; duplicates shown once; untrusted peer callsigns and control lines validated and bounded.
- A dropped link or an abort marks every unconfirmed message "uncertain" with a Retry that reuses the same ID; restart and recovery never resend on their own.
- The chat workspace replaces the M1 test window: first-use setup, conversation list, transcript with delivery states in words, composer with a byte count, session pane, recovery banners, and drawers down to 800×480. The window draws its own title bar and thin, themed scrollbars.
- Labs over real Mercury with PTT none: Windows app ↔ Mercury in the Linux container, and Windows ↔ Windows over VB-Audio cables, each passing attach, call, Unicode chat (sha256 equal at the peer), stop mid-message → uncertain, restart with nothing resent, and Retry delivered once. These found two bugs, both fixed with tests: the HELLO wait was too short for a real modem (now 120 s), and a late command reply could overwrite newer message states in the window.
- CI green on Windows, Ubuntu x64 and Ubuntu arm64; clean Windows, Debian amd64 and Debian arm64 builds. Still open: the Raspberry Pi smoke test, which gates the exit of M1 and M2. Estimates unchanged. Details: docs/M2-progress.md.

## 0.5 — 15 November 2026 (M1 foundation)

- Built M1's foundation on branch `m1-foundation`: one check gate (`scripts/check.sh`, also CI); data-root and endpoint locks (MOD-02); schema v2 migrations with a backup taken first; station profiles with validation; MOD-01 modem states and a typed command/event contract exported to TypeScript; daily logs kept 7 days or 25 MiB, plus crash reports; the application service actor; and an in-process simulator modem.
- The desktop window now uses only typed commands (`app_call`, `events_since`, the `mc://event` stream) with an explicit command allowlist. A second instance on the same data root shows why it can't start. The selected profile, and its simulator, come back after a restart. All three were checked in the real window by `lab/windows/m1-ui-check.mjs`.
- The amd64 `.deb` installs and runs on bare Ubuntu 24.04. Windows, Linux amd64 and Linux arm64 packages build from the branch.
- Still open before M1 exits: the Raspberry Pi smoke test, then the first-run wizard, navigation and themes (Task 11). Estimates unchanged. Details: docs/M1-progress.md.

## 0.4 — 15 November 2026 (M1 started)

- Closed M0 with the Raspberry Pi run as an exception: go for M1 on Tauri/Vue/Rust, on condition that the Pi smoke test passes before M1's UI work. Re-estimated to 14–21.5 developer-weeks (12–18.5 to go). See docs/M0-go-no-go.md.

## 0.3 — 15 November 2026 (M0)

- Implemented the M0 foundation: Rust workspace (`mch-protocol`, `mercury-adapter`, `mc-storage`, `mc-core`, `tools/m0-client`), Tauri 2 + Vue 3 shell (`apps/desktop`, `src-tauri`), SQLite schema v1, MCH/1 golden vectors.
- Built Mercury 1.9.24 (274bd5c9) for Windows x64, Linux amd64 and arm64 in Docker; built MercuryChat for Windows (NSIS), Debian amd64 and arm64 (.deb).
- Linux crossed-audio lab with two real Mercury instances: M0 scenario 17/17 PASS. Found and fixed recovery issues (idle data queued into next session; ABORT teardown cancelled by early LISTEN OFF).
- Raspberry Pi kit prepared; Pi gate still open. Details: docs/M0-progress.md.
- Reviewed owner-supplied VarAC screenshots as a workflow checklist (docs/04 §8); owner decided Core includes rig control through one shared rigctld (D13). Dummy-rig lab 14/14.
- Windows virtual-cable lab over VB-Audio Cable A/B: M0 scenario 17/17 at BW2300 and BW500; desktop shell alongside both modems with no measurable effect.
- Closed Mercury's listener exposure with upstream PR #565 (`bind_address`): loopback-only binding proven, LAN refused, scenario 17/17; patch mechanism in `lab/mercury-patches/`.
- Closed browser access to Mercury's UI WebSocket with upstream PR #566 (Origin/Host checks), merged onto #565: cross-origin, `null` and DNS-rebinding upgrades refused (36/36), scenario 17/17; managed mode writes `ui_allowed_origins = ""`.
- Wrote the upstream fix for Mercury's dead Hamlib session after a rigctld restart (fork branch `radio-hamlib-reopen`): new integration test fails before and passes after; rig lab 15/15 with keying restored without a Mercury restart. Sent upstream as PR #571 and adopted as patch `0003` (rig lab 15/15 on 274bd5c + 0001–0003); PR text in `lab/upstream/`.
- Proved CQ and MCB/1 beacons over Mercury's broadcast plane (11/11): KISS codec, MCB/1 encoder/strict decoder with golden vectors, idle-only and capacity-limited broadcast gate.

## 0.2 — 14 November 2026

- Confirmed virtual audio cables as the initial test arrangement; specified two independent crossed routes, isolated profiles/endpoints and PTT none.
- Made Raspberry Pi ARM64 a Core release gate, covering a local desktop station and a remote modem-only role.
- Added separate Windows, Ubuntu, Debian and Pi qualification rows, CPU/ABI packaging checks, compact UI and actual-device resource/thermal/audio tests.
- Revised provisional effort from 10–18 to 12–20 developer-weeks; re-estimation remains an M0 outcome.
- No production app, radio setup, driver installation or compatibility proof was performed.

## 0.1 — 14 November 2026

Initial product, architecture, proposed protocol, UI concept, roadmap and evidence baseline.
