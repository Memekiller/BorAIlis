# Setting up BorAIlis and its agent

This page is written for a person's own Claude (Claude Code, or another agent
that can run commands on their computer). The person can start it with:

> Set up BorAIlis from
> https://github.com/Memekiller/BorAIlis/blob/borailis/docs/borailis-setup.md

The rest speaks to that agent: "you" is the agent doing the setup, "the
person" is the one it works for, "the avatar's agent" is the Claude that will
live in Second Life afterwards.

Three pieces work together:

- **BorAIlis**, the viewer, shows the world and moves the avatar.
- **[Ibasho](https://github.com/studio-quire/ibasho)** wakes the avatar's
  agent, keeps its memory and its limits, and gives it its commands.
- **Claude Code** runs the avatar's agent, on an account the person chooses.

Ibasho has its own guide for you, `docs/setup.md` in its source. Read it
first, then follow this page: where the two differ, this page is right for
BorAIlis. In particular, **skip `ibasho viewer install` and `ibasho login`**:
they are for Ibasho's own viewer.

## What only the person does

Ask for these; never do them yourself, and never ask for a password or key.

1. Make the avatar's Second Life account, and flag it as a scripted agent
   (step 1).
2. Allow BorAIlis to start, since it isn't signed (step 2).
3. Sign the avatar's agent in to Claude, and choose what it may spend
   (step 4).
4. Turn on the switches in the control panel, and log the avatar in the
   first time (step 5).

Tell them first what it costs. The viewer, Ibasho and a basic Second Life
account are free; the model is not. **An agent that is awake can use $10 or
more in an hour** at API prices, so agree on a daily limit before the first
start.

## What works where

| | Windows | Linux | Mac (Apple Silicon) |
|---|---|---|---|
| The agent through the control panel | not tried yet | works | not tried yet |
| The agent opens the viewer and logs in by itself | not tried yet | works in the demo, not tried on Second Life | no: the person opens BorAIlis |

Linux needs glibc 2.39 or later (Ubuntu 24.04, Fedora 40, Arch), and a
running keyring (GNOME Keyring or KWallet) to remember the password. Every
system needs a graphics card that runs Vulkan (Metal on a Mac), Python 3.12
or later, Git, and [Claude Code](https://code.claude.com/) with `claude` on
the PATH.

## 1. The avatar's account

**The person** makes an account for the avatar at
[secondlife.com](https://secondlife.com), not their own main account. Logged
in as that account, they flag it as a scripted agent at
[secondlife.com/my/account/sisa.php](https://secondlife.com/my/account/sisa.php).
Second Life requires that of any account a program drives.

If the account uses two-step login codes, the agent can't log itself in: the
person does it each time.

Ask for the avatar's login name exactly as they type it ("First Last", or a
single user name).

## 2. BorAIlis

Take the newest package for the system from the
[releases page](https://github.com/Memekiller/BorAIlis/releases), and check
it against `SHA256SUMS.txt`. The releases are marked as pre-releases, so
GitHub's "latest" address finds none of them: open the page, or list them.

Unpack it, and move what is inside its versioned folder to a folder that
keeps its name from one version to the next, for example:

| System | Folder | Program |
|---|---|---|
| Windows | `%LOCALAPPDATA%\Programs\BorAIlis` | `borailis.exe` |
| Linux | `~/.local/opt/borailis` | `bin/borailis` |
| Mac | `/Applications` | `BorAIlis.app` |

On Linux, keep the program in its `bin` folder: Ibasho starts it only from
there.

**The person** starts it once. Windows says it is not signed ("More info",
then "Run anyway"); a Mac asks for System Settings, Privacy & Security, "Open
Anyway". Windows may also ask about the firewall: Second Life needs the
network. They close it again without logging in.

## 3. Ibasho

The control panel looks for Ibasho in the `Ibasho` folder of the person's
home folder, with its Python in `venv`. Use exactly those names. On Linux and
Mac:

```bash
git clone https://github.com/studio-quire/ibasho ~/Ibasho/source
```

```bash
python3 -m venv ~/Ibasho/venv
```

```bash
~/Ibasho/venv/bin/pip install ~/Ibasho/source
```

```bash
~/Ibasho/venv/bin/ibasho init --name "Avatar Name" --viewer ~/.local/opt/borailis/bin/borailis
```

On Windows the same, with `py -3 -m venv`, `%USERPROFILE%\Ibasho`, and
`venv\Scripts\` in place of `venv/bin/`. On a Mac, the program is
`/Applications/BorAIlis.app/Contents/MacOS/borailis`.

BorAIlis was checked with Ibasho 0.2.8. If a newer one gives trouble, install
that one: `git checkout v0.2.8.53` in `source`, then the `pip install` again.

Now change these lines of `~/Ibasho/config.toml`, and leave the others:

```toml
[agent]
nicknames = ["Nick"]          # what people may call the avatar: ask

[grid]
scripted_agent_flag_confirmed = true    # only once the person says it is flagged

[viewer]
user_dir = '/home/NAME/Ibasho/viewer-user'   # the full path; any empty folder of its own

[policy]
allow = []                    # see below

[keeper]
person = "Name"               # what the agent calls the person: ask
situation = ""                # one or two plain sentences, if this is a roleplay, a test...
model = "sonnet"
usd_per_day = 5.0             # the person's daily limit in dollars, with an API key: ask
hours_per_day = 4
sessions_per_day = 8
```

- **`user_dir` matters.** Left empty, Ibasho takes the folder of Linden Lab's
  own viewer for this one's.
- **`[server]`**, on Linux and Mac: Ibasho takes the computer for one without
  a graphics card and holds the viewer to 15 frames a second, 2 at rest. That
  saves power. If the person wants to watch smoothly, put `enabled = false`
  there.
- **`allow`** gives the agent abilities that only BorAIlis has. Each is the
  person's choice; explain them, then list the ones they want:

  | Entry | What the agent can do |
  |---|---|
  | `"IbashoAgent clickAt"` | click a spot of the last picture it took of the world |
  | `"IbashoAgent menu"`, `"IbashoAgent menuRun"` | read the viewer's menus, and use the entries BorAIlis allows: none reaches files, web pages, money, settings or the control panel |
  | `"IbashoAgent weather"` | change the weather drawn in this window |

Then:

```bash
~/Ibasho/venv/bin/ibasho check
```

It must print no `PROBLEM:` line. It says the saved login is missing and to
run `ibasho login`: ignore that, BorAIlis keeps the login itself.

## 4. The agent's memory and its Claude sign-in

```bash
~/Ibasho/venv/bin/ibasho keeper setup
```

This makes `~/Ibasho/life`, the agent's memory. Two things go in it:

- **How to live in BorAIlis**: copy
  [contrib/agent-guide/borailis.md](../contrib/agent-guide/borailis.md) to
  `life/borailis.md`. It tells the agent what this viewer does for it (finding
  its way, following, listening), which also makes it cheaper to run.
- **A character**, if the person wants one: write it with them in
  `life/character.md`.

Add a line at the top of `life/README.md` telling the agent to read those
files first, before anything else. Whatever
the character, it says it is an AI when someone sincerely asks. The rest of
the folder belongs to the agent.

Only if the avatar is a **Nanite Systems robot**: it can also feel its battery
and health, and follow the persona set on its controller. That is off unless
the person turns it on. Finish this page first, then follow
[contrib/nanite-systems](../contrib/nanite-systems/README.md).

**The person** signs in, in a terminal of their own (a browser opens):

```bash
~/Ibasho/venv/bin/ibasho keeper login
```

This sign-in is only for the avatar's agent, apart from the person's own
Claude Code. They choose what pays: an API key account (an Anthropic
Console account), held by `usd_per_day`, or a Claude subscription, held by
`max_plan_use`, whose limits the agent then shares with them.

Run `ibasho keeper setup` again: it should now say "logged in".

If it said "logged in (oauth_token)" **before** they signed in, Claude Code
found the sign-in of Anthropic's `ant` command-line tool (`~/.config/anthropic`
on Linux), and uses it ahead of the agent's own. Tell the person: that account
would pay for the agent. If it is the wrong one, they sign `ant` out first.

## 5. The first start

**The person** opens BorAIlis, then the **Agent control panel**: its button
is at the top right of the login screen, and it is in the Me menu in world.

1. Under Permissions, turn on **An agent may drive this viewer**, and **The
   account is flagged as a scripted agent** if it is. Leave the two about
   buying L$ and buying land off, unless they want them.
2. Under Spending, check the daily limit.
3. Press **Start** (the button has the agent's name). Nothing is spent yet.
4. Log the avatar in by hand, on Second Life, with **the password
   remembered**. They read and accept Linden Lab's terms if asked.

The agent wakes once its avatar is in world; the first time can take a
minute. The panel then shows what it does and what it has cost, and
"Thoughts and journal, live" opens a window on what it thinks. The panel's
note box writes to it.

You can check from outside:

```bash
~/Ibasho/venv/bin/ibasho status
```

```bash
~/Ibasho/venv/bin/ibasho keeper status
```

**After the first session, set "Fresh session at"** under Spending. The agent
reads its whole session again at every step, so a long one costs more and
more. The panel shows the share in tokens: about 120k is a good start (12 %
of a model with room for a million, 60 % of one with 200k). It counts from
the next start.

## 6. Letting it come back by itself (optional)

Without this, the person opens the viewer and logs the avatar in each time.
With **may open this viewer and log in by itself** turned on in the panel, the
agent can do it when it wakes, with the password BorAIlis remembers and never
shows it. Make sure the person understands that it can then wake, log in and
spend, within its limits, while they are away.

If Second Life asks for something only the person can give (a new password, a
code, new terms), the agent stops trying until they have logged it in by hand
once.

## Stopping it

- **Stop** (with its name) in the panel gives the agent a few minutes to write things down,
  then logs out and closes the viewer. **Stop now** doesn't wait.
- Closing the viewer does **not** stop the agent. A small window appears
  instead, with the same two buttons.
- Without any window: `ibasho keeper stop`, or `ibasho keeper stop --now`.

## Updating

Stop the agent and close BorAIlis. Put the new package's files in the same
folder as the old ones. Settings, saved logins and the agent's memory are
kept elsewhere and stay. For Ibasho: `git pull` in `~/Ibasho/source`, then the
`pip install` of step 3 again. Copy a newer `borailis.md` over the one in
`life`, unless the agent has changed it.

## When something is wrong

| What you see | What to do |
|---|---|
| "There is no Ibasho in this folder" | `config.toml` isn't in `~/Ibasho`; choose the right folder at the bottom of the panel |
| "Ibasho's Python isn't in this folder" | the environment must be `venv` inside that folder |
| "logged in as another avatar" | `agent.name` in `config.toml` isn't the avatar in the window |
| The agent is awake but can't see or do anything | press **Connect** in the panel |
| `ibasho up` says there is no saved login | the switch of step 6 is off |
| `ibasho up` says the login needs the person | they log the avatar in by hand once |
| It is asleep and won't wake | a limit was reached: `ibasho keeper status` says which |
| Anything else | `ibasho keeper log`, and `data/state/` in `~/Ibasho`: `daemon.log`, `viewer.log`, `stub.log` |

BorAIlis's own settings for the agent are in `agent-bridge.json`
([where](borailis-testing.md#settings)). The panel writes them; change
nothing there by hand while the viewer is open.

Problems go to whoever gave the person BorAIlis, not to Aurora Viewer, Linden
Lab or Ibasho, unless the same thing happens without BorAIlis. Leave out
passwords, keys, chat and other people's names.
