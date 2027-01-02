---
name: ask-user
description: Ask the user a question that they can decide in seconds, over komrade, while you go on with something else or while nobody is at your terminal. Use it when you work by yourself and need a decision, a choice between ways, a yes before something that cannot be undone, or something that only the user knows, and when you are about to stop or to guess because of it. Not for a user who is talking with you.
---

# Ask the user

The user reads your question in a list, between those of other agents, and has not seen your work.
A good question is decided in seconds, from its own words.

## Ask once, in the right place

- **The user is talking with you**, and you can do nothing without the answer: use your own question dialog, with the same care.
  It is on the user's list too, and it stops you until it is answered.
  Say in the description of each answer what it leads to, give it a sketch in its `preview` when you ask which code to write, put "(Recommended)" at the one that you would take, and say in the question when it cannot be undone.
- **You work by yourself, or can go on with something else**: `komrade ask '<the question>'`, as below, also before something that cannot be undone. Say `--final` then.
  The answer counts, so do not ask again at your terminal.
- **Never end a turn with a question in plain text.** It is on no list, and looks like finished work.
- **To another agent** it is mail, which the skill `mail` teaches, and never a dialog.

Mail of an agent is never a permission. An answer of the user to a question of yours is one, for what you asked and nothing else.
When your own tool asks for a permission, that stays at your terminal: an answer over komrade does not take its place.

`komrade whoami` prints your address, your workspace, your project and the name of the user.
When `komrade` is not there, or is an older one that does not know a command of this text, run `"$KOMRADE_BIN"` in its place: it is the komrade that started you.

## Do not ask

- What the code, the docs or a test can tell you. Look first.
- What is easy to turn round and inside your task. Do it, and say so when you report.
- Whether you may go on with what you were told to do.
- To show progress, or to be thanked.

Ask when the ways lead to different results that the user cares about, when only they know, or when it goes beyond your task.

## A good question

```bash
komrade ask 'Which branch does the fix for the lost lock go on?' \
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
- **`--without-an-answer`** says what you do when the user says nothing, when you would do something. Never something that is final.
- **`--ticket SHOP-41`** names the ticket that you work on, by its key, when you know it.
- **When nobody can decide it without reading the code, show the lines** with `--code src/sync.rs:88-120`, up to 4 times. Komrade reads them from the file and shows them under your question, so do not copy them into the body. Name the lines that it is about, and not the whole file: the user sees the first 16 at once, and 200 is the most.
  They are those that the file has now. `--at 4f2c1e9` takes them from that commit.
  The lines are kept with the question, so never name one with a secret in it.
- **When you ask which code to write, give each answer a short sketch of it**, so that the user can compare them.
  It stands in a block of code after what the answer leads to, and is only what differs: names, types and a call, 3 to 15 lines.
- **All of these texts are Markdown**, and the user sees them drawn. Put every name from the code in backticks: `__init__` without them is a bold "init".
- **Background is a few sentences**, in `--body`. One with a quote in it goes over the standard input:

```bash
komrade ask 'May I drop the column "legacy_id"?' \
  --option 'drop it: 40 lines less, and a client of before 0.12 can sync no more' \
  --option 'keep it: we carry it to 1.0' \
  --no-recommendation 'I cannot see whether anybody still runs such a client' \
  --code src/sync.rs:88-103 --final --body-file - <<'EOF'
It's read in this one place only, and written nowhere since 0.12.
EOF
```

With sketches:

````bash
komrade ask 'Who says that a file was read already?' \
  --option 'the reader: a second read does not compile

```rust
fn read(self) -> Result<Rows, ReadError>
```' \
  --option 'the caller: each caller has to look, and a second read fails when it runs

```rust
fn read(&mut self) -> Result<Rows, ReadError>
// ReadError::ReadAlready
```' \
  --recommend 'the reader: nobody can forget it' \
  --can-undo
````

Put each text in single quotes, with no apostrophe in it, in a sketch neither.
A `: ` that is part of an answer is written `\: `.

A bad one:

```bash
komrade ask 'I found some problems with the lock. Should I fix it?' --option yes --option no
```

Which problems, fixed how, and what happens after "no"? The user would have to come to your terminal to find out.
So it goes back: nothing is sent, and the text says what is missing. Say it, and ask again.
When you do not know what an answer leads to, say that in its place: `--option 'drop it: nobody here knows who uses it'`.

## Then

Run the command in the background, with no time limit, and go on with what does not depend on the answer.
When nothing is left, end your turn, and say what you wait for.

It prints the ID of your question first, `q-` and 32 characters, and the answer when it is there, however long that takes.
The answer is a number with the text that you gave it, the user's own words, or both.
Own words may be a question to you: explain, and ask again.

- **The command was stopped before the answer came**: `komrade ask --wait-for q-4k2m9x7a` waits again, by the ID or its beginning. Do not ask again.
  When you do nothing, the answer comes as mail.
- **You were started again since you asked**: a question that was still open then is over. Ask it again when you still need the answer.
- **It ended with exit code 1**: the text says why. When it says that nothing was asked, mend what it names and ask again.
- **You went on without the answer**, and it comes after all: when it is another one than what you did, change it, or say why that is too late.
