Feature: Search finds a box wherever it stands

  Search reads the whole architecture, never just the picture: a box
  standing closed and a declaration switched off answer all the same. A box
  answers to its name on disk, a directory also to each of its marks, by
  the package name and by the label alike. Revealing a hit makes the
  picture show it: what stands above it opens, what hides it switches on,
  and the answer is the box it shows as.

  Scenario: A box is found by its name on disk
    Given a source file "docs/guide.md" containing:
      """
      How to start.
      """
    And a source file "README.md" containing:
      """
      About the project.
      """
    When the project is inspected
    And the boundaries are viewed
    Then searching for "guide.md" finds "docs/guide.md"

  Scenario: A directory is found by the package name of its mark
    Given a Rust package "acme-engine" at "crates/engine"
    And a Rust package "acme-app" at "crates/app"
    When the project is inspected
    And the boundaries are viewed
    Then searching for "acme-engine" finds "crates/engine"

  Scenario: A directory is found by the label of its mark
    Given a Go module "example.com/api" at "services/api"
    And an npm package "@acme/web" at "services/web"
    When the project is inspected
    And the boundaries are viewed
    Then searching for "go module" finds "services/api"
    And searching for "npm package" finds "services/web"

  Scenario: A declaration is found by its name inside closed boxes
    Given a Rust package "engine" at "crates/engine"
    And a source file "crates/engine/src/lib.rs" containing:
      """
      pub struct Simulator;
      """
    When the project is inspected
    And the boundaries are viewed
    Then the boundaries do not include "Simulator in crates/engine/src/lib.rs"
    And searching for "Simulator" finds "Simulator in crates/engine/src/lib.rs"

  Scenario: A hit on a declaration whose kind is switched off switches that kind on
    Given a Rust package "engine" at "crates/engine"
    And a source file "crates/engine/src/lib.rs" containing:
      """
      pub struct Simulator;
      """
    When the project is inspected
    And the boundaries are viewed
    And the types of "Rust" are switched off
    Then searching for "Simulator" finds "Simulator in crates/engine/src/lib.rs"
    When the hit "Simulator in crates/engine/src/lib.rs" of the search for "Simulator" is revealed
    Then the revealed hit shows as the boundary "Simulator in crates/engine/src/lib.rs"
    And the boundary "crates/engine/src/lib.rs" contains "Simulator in crates/engine/src/lib.rs"

  Scenario: A hit on a directory whose marks are switched off switches that analyzer's marks on
    Given a Rust package "acme-engine" at "crates/engine"
    And an npm package "@acme/engine" at "crates/engine"
    And a Rust package "acme-app" at "crates/app"
    When the project is inspected
    And the boundaries are viewed
    And the boundary "crates" is expanded
    And the marks of "Rust" are switched off
    And the marks of "TypeScript" are switched off
    Then the boundary "crates/engine" carries no marks
    And searching for "acme-engine" finds "crates/engine"
    And searching for "npm package" finds "crates/engine"
    When the hit "crates/engine" of the search for "acme-engine" is revealed
    Then the revealed hit shows as the boundary "crates/engine"
    And the boundary "crates/engine" carries the marks "rust crate acme-engine"
    And the boundary "crates/app" carries the marks "rust crate acme-app"

  Scenario: A hit under closed boxes opens them and shows as the hit itself
    Given a Go module "example.com/shop" at "."
    And a source file "store/orders/orders.go" containing:
      """
      package orders

      func PlaceOrder() {}
      """
    And a source file "store/store.go" containing:
      """
      package store
      """
    When the project is inspected
    And the boundaries are viewed
    And the hit "PlaceOrder in store/orders/orders.go" of the search for "PlaceOrder" is revealed
    Then the revealed hit shows as the boundary "PlaceOrder in store/orders/orders.go"
    And the boundary "store" contains "store/orders"
    And the boundary "store/orders" contains "store/orders/orders.go"
    And the boundary "store/orders/orders.go" contains "PlaceOrder in store/orders/orders.go"

  Scenario: A hit on an upper directory of a folded chain shows as the folded box
    Given a Go module "example.com/lint" at "tools/lint"
    And a source file "README.md" containing:
      """
      About the tools.
      """
    When the project is inspected
    And the boundaries are viewed
    And the hit "tools" of the search for "tools" is revealed
    Then the revealed hit shows as the boundary "tools/lint"
    And the boundary "tools/lint" is drawn as "tools/lint"
