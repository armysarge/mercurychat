# MercuryChat roadmap

MercuryChat is in beta. It has not been tested on air. The dates below are targets, not promises.

| Release | Target |
| --- | --- |
| Public beta (Windows and Linux) | Out: 0.5.0-beta.1 (6 December), beta.2 (9 December) and beta.3 (12 December 2026) |
| 1.0 | February 2027 |

## Built so far

- **Chat:** calls and auto-answer, a saved outbox, delivery receipts from the other station, and recovery that marks unconfirmed messages as uncertain instead of resending them.
- **Discovery:** CQ, beacons, short broadcast messages and the heard list.
- **Station tools:** QSO logging with ADIF and CSV export, macros, history search and desktop notifications.
- **Rig control:** the bundled or your own Hamlib `rigctld`, FLRig, or MercuryChat's own CAT control with importable command files. PTT is cross-checked against the modem.
- **Operator extras:** QSY proposals, SNR and station information requests, and extended beacons.
- **Files:** consent before receiving, compression, photo shrinking and a checksum on every received file.
- **Live readings:** SNR, transmit or receive, queued bytes, throughput, audio health and the radio's frequency.
- **Languages:** English, Spanish, French and Brazilian Portuguese.
- **Packaging:** a built-in Mercury modem, a first-run wizard, a diagnostics file, a Windows installer, and `.deb` and Arch packages.
- **Updates and the tray:** automatic updates on Windows (a notice on Linux), start when you sign in, and keep running in the tray.
- **Audits:** a security audit before the first beta, and a bug audit whose fixes are all in 0.5.0-beta.3.

## Still open from the beta checklist

- **Done:** the security audit. Web pages can no longer drive the radio or the modem, the data folder is private on Linux, and the dependencies are clean. See the changelog.
- **Done:** release notes that say an existing Mercury or `rigctld` is not protected by our patches (in every beta's release text).
- **Done:** release builds with the latest Mercury and Hamlib, approved by hand.
- **Done:** a check in Firefox, Chrome and Edge that a web page cannot drive the radio or the modem (`crates/mercury-adapter/tests/browser_guard.rs`, 12 December 2026).
- A clean install test of the Windows installer on a fresh machine.
- Start time and memory over a long run, measured on that install.

## Beta 2 (all in 0.5.0-beta.3 or the next beta)

- **Done:** **automatic updates**: a check once a day, on by default, one switch to turn it off (Settings → Updates). On Windows a signed update installs only on Install now or at quit, and only while the station is idle; Linux shows a notice.
- **Done:** **start when I sign in**, with a **system tray icon** and a start-in-the-background option, and **when I close the window**: a setting to quit or keep running in the tray, so notifications and sounds still come through (Settings → This computer).
- **Done:** **chat extras** that need a small protocol addition: a typing indicator, message reactions, a link check (ping) and "I'm away". They go together behind a capability flag so older stations are unaffected.
- **Done:** **wizard**: a "This computer" step (start with the computer, closing the window, updates, sounds), and the language chosen on the first page.

## Before 1.0

- **Encryption** is the Mercury modem's own, and is *in the beta*: messages and files between two stations that hold each other's public key, never on by default. Setting up keys for your own Mercury comes later (see below). Encrypting amateur radio traffic is illegal in most countries: MercuryChat says so and requires you to acknowledge it, and lawful use is your responsibility.
- **Signed messages**, built so that field testing covers them.
- **Field testing on air** between two stations with real radios, including longer sessions on links of varying quality.
- **Modem benchmark:** Mercury against VARA HF over the same simulated channels.
- **Raspberry Pi (ARM64)** testing and packages.
- **Busy detector calibration:** measure the channel and suggest how loud a signal must be to count as busy, with manual settings too, for noisy locations. Waits for Mercury to take these settings by command ([Rhizomatica/mercury#781](https://github.com/Rhizomatica/mercury/pull/781)).

## After 1.0

In planned order. Each item needs its own protocol proposal and tests before it ships.

1. **Animated tour** of the app for new users. *Done early: in the beta, offered once and under Settings → About.*
2. **Network station service:** your station (the desktop app, or a Raspberry Pi with no screen) can be controlled from another device over an encrypted connection. Devices are paired with a QR code and can be revoked. The modem's own ports are never exposed.
3. **MercuryChat Mobile:** an Android app first, then iOS, working as a remote screen for your station. The radio, modem and audio stay with the station.
4. **MercuryMail:** addressed mail that is delivered later, with mailbox limits, expiry and delivery states, kept separate from chat.
5. **Relay:** opt-in passing of messages through other stations, with a hop limit, expiry and receipts.
6. **GPS, world map and spotting:**
   - **GPS device:** connect a GPS receiver for your own station's position.
   - **World map:** the stations you have contacted and heard, with a date picker that starts on today. *In the beta: pins from grid locators, with the Maidenhead grid; GPS positions and gateway pins come later.*
   - **Positions:** each callsign is placed from a GPS position when one is known, otherwise from its grid locator. Email and AI gateway stations appear as pins on the map.
   - **PSK Reporter:** report the stations you hear to PSK Reporter. This sends data over the internet, so the setup guide says so and Settings has the switch. *In the beta: on by default (owner's decision, 2 Dec 2026).*
7. **Other integrations:** logging programs, forms and an email gateway, each as a separate option with its own internet permission. A station that runs a gateway (email, AI) can advertise it in its beacon with a short abbreviation, with a switch per gateway, and only once that gateway is set up and working.
8. **Frequency slots:** first dial-offset slots set through rig control, later audio slots inside the passband, which need a change to Mercury.
9. **User manual:** a PDF with screenshots generated from the app.

## After everything above

- **Games over the air:** turn-based games between two stations, such as tic-tac-toe, battleships and chess.

## Ideas, not yet scheduled

- **Interface modes:** Simple, Advanced and later EmComm layouts. Held until most features are in.
Each would need a place in the order above before work starts.

- **Chat sounds:** short sounds in chat.
- **Bandwidth choice:** pick a narrow (about 500 Hz) or wide (about 2300 Hz) QSO. This depends on what the Mercury modem supports.
- **Spell check** as you type.
- **UI modes:** Simple, Advanced and EmComm layouts.
- **More languages:** at least 10 in total.
- **VHF and UHF, including FM:** use MercuryChat on the VHF and UHF bands with FM radios, handhelds and repeaters, and not only on HF. Mercury's modes are made for HF single sideband, so this needs a modem that works over an FM channel, plus the frequency lists, band limits, rig control and PTT handling that go with it. Not scheduled until that modem is chosen.
- **Winlink:** send and receive Winlink email from MercuryChat through the Winlink network. Winlink works through its own gateways and protocols, so this needs a way to talk to them that Mercury does not provide today; how is not decided. Not scheduled.
- **Encryption keys for your own Mercury, set up from MercuryChat:** waits until Mercury can do all of it by command, whether it runs on this computer or another one. So far its development branch can show the station's public key and list, add and remove trusted stations, with adding and removing only from the same computer. Creating the station key and choosing the encryption mode are still done in Mercury ([Rhizomatica/mercury#732](https://github.com/Rhizomatica/mercury/issues/732)).
