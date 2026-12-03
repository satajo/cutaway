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

A file is drawn quieter than a directory, and a closed directory is drawn as
a small open one, so that the two read apart by more than their names. The
name of a closed directory stands where it stays when the directory opens.

A closed directory shows the number of files that opening it would reveal, at
any depth, so that a reader sees where there is much to explore before opening
anything. Files a plan adds count. In a comparison the files of both versions
count, so a moved file counts twice, as the picture draws it: one removal and
one addition.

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

## Arrangement

An open directory shows its files and its subdirectories apart: the files
together at the start of the box, the subdirectories after them. A
subdirectory is somewhere to explore further and a file is what the directory
itself holds; mixed together, neither reads at a glance.

The files come first because they are small. They barely move while the
subdirectories open and grow away from them.

Within each of the two groups, dependencies set the order and names settle the
rest. Boxes that depend on one another stand in the order of the dependency,
the dependent before what it depends on. Boxes with no dependency among them
stand in order of name, whatever the case of its letters.

The files stand in a table, its rows sharing columns. The subdirectories pack
row by row and share no columns: an open directory would otherwise widen a
whole column of closed ones, which a deep tree opened in a few places cannot
afford.

Opening or closing a box changes the sizes of boxes and never the order they
stand in. A reader who opens a box finds everything else where it was, pushed
apart and not shuffled.

A switch may rearrange the picture. It changes the dependencies the order
rests on, and an order whose reason is not drawn would mislead.

The box that is opened or closed stays where it is on the screen. The rest of
the picture takes its new place around it at once, without gliding. This holds
for every way of opening or closing one box, opening it all the way down
included, in Explore and in Compare. An action that changes many boxes at
once, such as a switch, names no box to hold and is not bound by this.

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
