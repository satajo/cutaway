# The picture

The picture draws the architecture model as nested boxes with arrows between
them. What the model is, and what analyzers add to it, is in
[model.md](model.md).

## Boxes

There is one box for every directory and every file, named as on disk and
nested as on disk. A directory's name ends in a slash (`crates/`), so a
directory reads as one wherever its name is written.

Everything stands inside one root box, named after the repository's directory.
The root box ties every item of the repository into one outline. It starts
open, showing the first layer of the repository.

Opening a box reveals one layer of its contents. A file opens to show the
declarations inside it.

Directories and files cannot be hidden. They are the structure; closing a
directory is the way to see less of it.

## Folding

A directory whose only content is one directory folds with it into a single
box named by both segments (`crates/app/`).

A directory is never folded into a file. A directory holding a single file is
a box containing that file, so that files and directories always read apart.

The root box never folds: a repository holding only `src/` shows the root box
containing `src/`.

A folded box stands for every directory in it: an arrow ending at any of them
attaches to the box, and the box shows the marks of all of them. Acting on the
box addresses the deepest directory.

Folding is a matter of presentation. It never reads as a change when two
versions are compared.

## Marks

A box shows each of its marks as a small text label in its top right corner,
the name being in the top left. The label names the kind of mark in full,
ecosystem included ("rust crate", "go module"), set in a very small font and
in a colour of its ecosystem: a Rust crate shows "rust crate" in Rust orange.
A directory carrying several marks shows their labels in a row.

Words are used and not an icon, because words need no learning and a new
ecosystem brings only a label and a colour.

The side panel gives each mark with the name of its package ("rust crate
acme-engine"), and search finds a box by it. A mark never takes the place of
the box's name.

Search finds a box by its name on disk or by any of its marks.

## Arrows

An arrow attaches to the nearest visible box. Dependencies between the
contents of two closed directories show as one arrow between the two boxes,
whatever their kinds, and the arrow's detail lists the dependencies it carries
and the kind of each.

A dependency can end at a directory that contains its start: a manifest
depending on a package at the repository root, a file importing a package it
sits inside. While that directory is open, the arrow runs from the inner box
to the frame around it. What otherwise passes between a box and its own
contents stays inside the box and draws nothing.

An import and a declared dependency draw alike. The switches and the arrow's
detail tell them apart; the canvas does not.

## Switches

Every kind of result of every analyzer can be switched on and off by itself:
its marks, its declared dependencies, its imports, its types, its functions,
its inline modules.

A whole analyzer can be switched in one action. With an analyzer off, the
picture is as if that analyzer had not run; the tree stays whole. What that
analyzer could not read is no longer declared either: with nothing of its
reading in the picture, nothing of it is missing.

A kind can be switched across all analyzers in one action, such as every
function.

Only an analyzer that found something in the repository offers switches.
Everything starts switched on.

Search looks through everything, switched on or off. A hit on something
switched off switches it on.

What a plan adds belongs to no analyzer, so it shows whatever is switched off.

A switched-off kind of declaration draws no box, and what it holds stands in
the box above it: with types off and functions on, a type's methods stand
directly in the file.

The reason: what the analyzers add is detail over the tree, and a reader
wants to shift focus between layers of it, for example to read the graph of
one ecosystem's package dependencies without the imports of every language
drawn over it.
