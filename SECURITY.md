# Security policy

MercuryChat controls a radio and talks to a modem, so a security fault can have real-world effects: a transmission nobody asked for, or private data read by someone else. We take reports seriously and are grateful for them.

## Reporting a vulnerability

**Please do not open a public issue or pull request for a security problem.**

Use GitHub's private reporting: on the repository's **Security** tab, choose **Report a vulnerability**. That opens a private conversation with the maintainer. If you cannot see that option, open a public issue that says only that you have a security report and asks how to send it, with no details, and we will arrange a private way.

Please include:

- what you found and what it can do (for example "a web page can key the radio");
- the version and the system (Windows or Linux, the MercuryChat version from Settings → About);
- the steps to reproduce it, or a small script, using Hamlib's dummy rig and not a real radio where you can;
- whether you have told anyone else.

## What to expect

This is a small project run by a volunteer. We aim to reply within a week, to say whether we can reproduce the problem, and to agree a date to publish a fix. Please give us a reasonable time to fix it before you make it public; we will credit you in the release notes unless you prefer not to be named.

## What is in scope

- The MercuryChat app: the desktop program, its built-in radio (CAT) control and server, the way it handles data from the air, files, its database and its settings.
- The programs MercuryChat ships and starts for you, in the form we ship them (Mercury and Hamlib's `rigctld`, with our patches).
- The build and release scripts and the GitHub workflows, for example a way to slip altered code into a release.

Problems in Mercury or in Hamlib themselves are best reported to those projects as well; tell us too so we can patch the bundled copy.

## Things we already know

- **Callsigns are not authenticated on a link in the clear.** The callsign in a message is a claim; nothing verifies it. An encrypted link is made only with a station whose key you added, under the callsign you gave it. Signed messages are planned (see the [roadmap](ROADMAP.md)).
- **Everything is sent in the clear unless you turn encryption on**, as amateur radio rules generally require. Encryption is the Mercury modem's own: it covers a connected link's data, not callsigns, CQ, beacons or broadcasts. An attacker on the air can force a link to come up unencrypted; MercuryChat then holds your messages until you say otherwise.
- **The station's private key is a file** in the app's data folder, readable by your user and not protected by a passphrase.
- **Hamlib's `rigctld` does not yet turn away web pages.** This covers the `rigctld` inside MercuryChat and any you run yourself. Hamlib has been told; we will take their fix when it is released. MercuryChat's built-in radio control and the Mercury we ship do turn them away. Until Hamlib fixes it, close web pages you do not trust while you transmit through `rigctld`.
- **Your own Mercury** ("existing modem") is not protected by the patches we ship, for the same reason: keep it off a network and close pages you do not trust while you transmit.
- Another program or user on the same computer can also use the local radio and modem ports. That comes with these protocols.
- The app is an early alpha and has not been tested on the air.

## Supported versions

Until 1.0, only the latest release and the current `main` branch get fixes.
