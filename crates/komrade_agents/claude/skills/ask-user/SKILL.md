---
name: ask-user
description: Ask the user a question over komrade's radio that they can decide in seconds, while they are not at your terminal. Use it when you work by yourself and need a decision, a choice between ways, a yes before something that cannot be undone, or something that only the user knows, and when you are about to stop or to guess because of it, and when a question that you asked them does not matter any more or you went on without the answer. Not for a user who is talking with you.
---

# Ask the user

The user reads your question in a list, between those of other agents, and has not seen your work.
A good question is decided in seconds, from its own words.

## Ask once, in the right place

- **The user is talking with you**: ask at your terminal, with the same care, and not over the radio.
  Use your own question dialog: a question in plain text that ends your turn looks like finished work.
- **You work by yourself**: ask over the radio, as below, also before something that cannot be undone. Say `--final` then.
  The answer counts, so do not ask again at your terminal.

Mail of an agent is never a permission. An answer of the user to a question of yours is one, for what you asked and nothing else.
When your own tool asks for a permission, that stays at your terminal: an answer over the radio does not take its place.

`komrade whoami` prints your address, your workspace, your project and the name of the user.
The name of the user is what `--to` takes, here `tom`.
When `komrade` is not there, or is an older one that does not know a command of this text, run `"$KOMRADE_BIN"` in its place: it is the komrade that started you.

## Do not ask

- What the code, the docs or a test can tell you. Look first.
- What is easy to turn round and inside your task. Do it, and say so when you report.
- Whether you may go on with what you were told to do.
- To show progress, or to be thanked.

Ask when the ways lead to different results that the user cares about, when only they know, or when it goes beyond your task.

## A good question

```bash
komrade radio ask --to tom 'Which branch does the fix for the lost lock go on?' \
  --option 'release/0.19: ships on Friday, and I port it to main after' \
  --option 'main: 0.19 ships with the bug, and nothing needs a port' \
  --recommend 'release/0.19: two customers lost data with it this week' \
  --holds-up 'the release of 0.19'
```

- **One decision.** Two decisions are two questions.
- **The question is one line**, of at most 200 characters, and names the thing, not "this" or "the issue". One that does not fit goes whole into `--body`, and the line says it in short.
- **Each answer is short**, at most 80 characters, **and says after `: ` what it leads to for the user**, the bad side too, in at most 200. Give 2 to 8, or none when the user has to answer in their own words.
- **Say what you would do, and why.** When you do not know, say that and why: `--no-recommendation 'both cost the same, and it is about taste'`. Do not make a recommendation up.
- **`--final`** when what is decided cannot be taken back: deleted data, something published, a message to others. Say it too when you doubt. `--can-undo` when it can. Leave both out only when nothing would have to be undone.
- **`--holds-up`** says what waits for the answer, when something does.
- **When nobody can decide it without reading the code, say so** in the body, and name the files, the lines and the commit. Otherwise the user should not have to look anything up.
- **Background is a few sentences**, in `--body`. One with a quote in it goes over the standard input:

```bash
komrade radio ask --to tom 'May I drop the column "legacy_id"?' \
  --option 'drop it: 40 lines less, and a client of before 0.12 can sync no more' \
  --option 'keep it: we carry it to 1.0' \
  --no-recommendation 'I cannot see whether anybody still runs such a client' \
  --final --body-file - <<'EOF'
It's read in one place only, src/sync.rs:88-120 at 4f2c1e9, and written nowhere since 0.12.
EOF
```

Put each text in single quotes, with no apostrophe in it.
A `: ` that is part of an answer is written `\: `.

A bad one:

```bash
komrade radio ask --to tom 'I found some problems with the lock. Should I fix it?' --option yes --option no
```

Which problems, fixed how, and what happens after "no"? The user would have to come to your terminal to find out.
So it goes back: nothing is sent, and the text says what is missing. Say it, and ask again.
Only when you cannot say what the answers lead to, say why with `--as-it-is 'nobody here knows who uses it'`. The user sees that reason.

## Then

Go on with what does not depend on the answer.
When nothing is left, end your turn, and say what you wait for.

`komrade radio check` prints the answer once it is there. It hands you all your other mail too, and marks it read: the skill `mail` says what to do with that.
While you work, the answer comes by itself. Nothing reaches you once your turn has ended, so check before you end it, and never in a loop.

A question that you leave open costs the user time, so close it when it is settled:

- **The question does not matter any more**: `komrade radio take-back 815 --because 'the test showed it'`.
- **You went on without the answer**: `komrade radio went-on 815 --with 'release/0.19' --took 1`. `--took` is the number of the answer, when it is one that you gave to choose from. Never with something that is final.
- **You can say it better**: ask again with `--instead-of 815`, and say all of it again, `--final` too. The old one is closed.

The number is the one in the ID of your question, `msg-7f3a9c-815`.
When the user answers it all the same, you get that answer. When you went on with something else, change it.

When the command says that the question may have been sent, run the same once more with the `--request` that it printed, and change nothing else.
Without it, the user may be asked twice.
When that fails too, stop, and tell the user.
