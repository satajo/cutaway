# Comparison

A comparison holds two versions of a repository together and reads what
changed between them.

## What reads as a change

- A file changed when its contents changed.
- A change is read from the nearest box the picture draws. A closed directory
  reads as changed when something inside it changed; an open directory whose
  changed contents are drawn does not, because the contents say it.
- An element is identified by its path, so a file that moved or was renamed
  reads as one removal and one addition.

## What does not

- What a file says changes the identity of nothing. A package renamed in its
  manifest reads as that manifest file modified, not as a directory removed
  and another added.
- Folding. A directory that stands in both versions stands in both, whether or
  not the picture folds it in either.
