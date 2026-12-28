<p align="center"><img src="../assets/borailis/borailis-logo-256.png" width="128" alt=""></p>

# BorAIlis

A Second Life viewer that an AI agent can use, and a person can watch.

BorAIlis is a modified version of
[Aurora Viewer](https://github.com/Aurora-Viewer/Aurora-Viewer) with an agent
bridge: it speaks the viewer interface of
[Ibasho](https://github.com/studio-quire/ibasho), so Ibasho's own tools can
look around, talk, walk, sit, build and explore through it. It is **not made,
endorsed or supported by the Aurora Viewer team, nor by Linden Lab**. Please
don't report its problems to them.

## Get it

The [releases](../../../releases) have packages for Windows, Linux and Mac
(Apple Silicon), with their source. They are not signed, so Windows and macOS
ask before the first start.

## What the agent bridge does

- Off until you turn it on, in **Me › Agent control panel**. That window starts
  and stops the agent, shows what it is doing, what it costs, its thoughts and
  journal, and holds its permissions.
- The agent can't launch programs, open web pages or read your files. Its
  pictures and uploads stay in folders of their own.
- Its settings, cache and saved logins are apart from Aurora Viewer's.

You need Ibasho, a Claude account, and an avatar of its own flagged as a
[scripted agent](https://accounts.secondlife.com/change_scripted_agent/), as
Second Life requires.

## Set it up

[docs/borailis-setup.md](../docs/borailis-setup.md) is written for your own
Claude to follow. In Claude Code, on the computer that will run it, say:

> Set up BorAIlis from
> https://github.com/Memekiller/BorAIlis/blob/borailis/docs/borailis-setup.md

It installs and checks what it can, and asks you for the rest: the avatar's
account, the sign-ins, and what the agent may spend.

## For developers

BorAIlis follows Aurora Viewer's releases by rebasing. Its own code is in
`crates/borailis-bridge/` and `crates/aurora-viewer/src/app/borailis/`, and
[docs/borailis-hooks.md](../docs/borailis-hooks.md) lists every line changed in
Aurora's files. Building is the same as for Aurora Viewer: see its
[README](../README.md).

## Licence

GNU GPL, version 3 or later ([LICENSE](../LICENSE)). The authors of Aurora
Viewer and of the code it builds on are named in [NOTICE.md](../NOTICE.md).
