# Responsiveness

Cutaway's window never freezes, and work on an open project answers at once.

The reason: Cutaway exists to read codebases larger than a person can read
file by file, so a large repository is the ordinary case and not the edge of
what it must handle.

## Reading a version

Reading a version of a repository is the one piece of work whose length
depends on something outside Cutaway's control. It happens when a repository
is opened and when a comparison reads a version.

Reading happens in the background. The window keeps painting and keeps
answering while it runs.

Reading uses every core of the machine. What it yields is the same as reading
on one core would yield: the same model and the same declared gaps.

### Opening a repository

The window clears to a loader as soon as a repository is chosen. The project
that was open before is gone from that moment, whether the new one opens or
fails to. A failed open shows its error.

The loader names the step in progress and shows the number of files read out
of the number to read.

Opening cannot be cancelled, and another repository cannot be opened until
the one in progress has opened or failed.

### Reading a version for a comparison

Only the comparison's picture shows the loader. The rest of the window stays
in use: the reader can go back to Explore and work there while the version is
read.

The version pickers wait until the read has ended.

## Work on an open project

Everything a reader does to an open project is answered in the same step, on
the picture in front of them: opening and closing boxes, switches, scope,
search, selection, and every edit of the plan. None of it shows a loader, and
the picture never trails behind the action.

The reason: [picture.md](picture.md) holds the opened box in place while the
rest takes its new place at once. A picture that arrived a moment after the
click could not keep that promise.

So this work has to be fast, and stay fast as a project grows:

- The time an action takes grows in step with the size of the project and of
  what is drawn, never faster.
- Nothing that spans the whole project is worked out again for every frame.

### The budget

The reference is a repository of about 11,000 elements and 54,000
dependencies with every box open. On it, one action on the open project takes
at most half a second.

Half a second is the worst case we accept at that size, not a goal for
pictures of ordinary size. We do not hold the reference to an instant answer:
that would take rebuilding only the part of the picture an action changed,
which we judge to be worth less than it costs.

## Keeping it fast

A bench target times the actions on an open project against a generated graph
of the reference size and reports each against the budget.

It is run by hand and is no part of the check every change must pass. Timing
inside that check would slow it for every change and fail by chance.
