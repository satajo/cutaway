Feature: Dependencies run between the boxes of the tree

  A dependency is an import, which code in a file writes, or a declared
  dependency, which a manifest states for its package. An import starts at
  the file or the declaration that writes it and ends at the most specific
  thing it names: a declaration, else a file, else the directory it names.
  A declared dependency runs from the manifest or BUILD file to the
  directory marked as the package it names, or to the file of that package
  a label names. Only what lies inside
  the repository is an end. An arrow attaches to the nearest box the
  picture draws, and the dependencies between two closed boxes draw as one
  arrow listing every dependency behind it with its kind.

  Scenario: Code in a crate root starts its arrows at the root file
    Given a Rust package "app" at "crates/app" depending on "engine" at "crates/engine"
    And a source file "crates/app/src/lib.rs" containing:
      """
      use engine::Engine;

      pub struct App;
      """
    And a Rust package "engine" at "crates/engine"
    And a source file "crates/engine/src/lib.rs" containing:
      """
      pub struct Engine;
      """
    When the project is inspected
    And the boundaries are viewed
    And every boundary is opened
    Then a connection goes from "crates/app/src/lib.rs" to "Engine in crates/engine/src/lib.rs"
    And no connection goes from "crates/app" to "Engine in crates/engine/src/lib.rs"
    And no connection goes from "crates/app/src" to "Engine in crates/engine/src/lib.rs"
    And no connection goes from "App in crates/app/src/lib.rs" to "Engine in crates/engine/src/lib.rs"

  Scenario: An import naming a declaration ends at the declaration
    Given a Go module "example.com/shop" at "."
    And a source file "store/store.go" containing:
      """
      package store

      func Open() {}
      """
    And a source file "cmd/main.go" containing:
      """
      package main

      import "example.com/shop/store"

      func main() {
          store.Open()
      }
      """
    When the project is inspected
    And the boundaries are viewed
    And every boundary is opened
    Then a connection goes from "cmd/main.go" to "Open in store/store.go"
    And the connection from "cmd/main.go" to "Open in store/store.go" carries "import" dependencies

  Scenario: An import naming a private item ends at the file holding it
    Given a Rust package "app" at "crates/app" depending on "engine" at "crates/engine"
    And a source file "crates/app/src/lib.rs" containing:
      """
      use engine::physics::Body;
      """
    And a Rust package "engine" at "crates/engine"
    And a source file "crates/engine/src/lib.rs" containing:
      """
      pub mod physics;
      """
    And a source file "crates/engine/src/physics.rs" containing:
      """
      struct Body;
      """
    When the project is inspected
    And the boundaries are viewed
    And every boundary is opened
    Then a connection goes from "crates/app/src/lib.rs" to "crates/engine/src/physics.rs"
    And the connection from "crates/app/src/lib.rs" to "crates/engine/src/physics.rs" carries "import" dependencies

  Scenario: An import naming a module ends at the file of the module
    Given a Rust package "app" at "crates/app" depending on "engine" at "crates/engine"
    And a source file "crates/app/src/lib.rs" containing:
      """
      use engine::physics;
      """
    And a Rust package "engine" at "crates/engine"
    And a source file "crates/engine/src/lib.rs" containing:
      """
      pub mod physics;
      """
    And a source file "crates/engine/src/physics.rs" containing:
      """
      pub fn step() {}
      """
    When the project is inspected
    And the boundaries are viewed
    And every boundary is opened
    Then a connection goes from "crates/app/src/lib.rs" to "crates/engine/src/physics.rs"

  Scenario: An import of a crate whose root file the sources do not hold ends at the marked directory
    Given a Rust package "app" at "crates/app" depending on "engine" at "crates/engine"
    And a source file "crates/app/src/lib.rs" containing:
      """
      use engine::Engine;
      """
    And a Rust package "engine" at "crates/engine"
    When the project is inspected
    And the boundaries are viewed
    And every boundary is opened
    Then a connection goes from "crates/app/src/lib.rs" to "crates/engine"
    And the connection from "crates/app/src/lib.rs" to "crates/engine" carries "import" dependencies

  Scenario: An import of an npm package with no entry file ends at the marked directory
    Given an npm package "@acme/app" at "packages/app" depending on "@acme/core"
    And a source file "packages/app/src/index.ts" containing:
      """
      import { core } from "@acme/core";
      """
    And an npm package "@acme/core" at "packages/core"
    When the project is inspected
    And the boundaries are viewed
    And every boundary is opened
    Then a connection goes from "packages/app/src/index.ts" to "packages/core"
    And the connection from "packages/app/src/index.ts" to "packages/core" carries "import" dependencies

  Scenario: A Go package import ends at the package's directory
    Given a Go module "example.com/shop" at "."
    And a source file "store/store.go" containing:
      """
      package store

      func Open() {}
      """
    And a source file "cmd/main.go" containing:
      """
      package main

      import "example.com/shop/store"
      """
    When the project is inspected
    And the boundaries are viewed
    And every boundary is opened
    Then a connection goes from "cmd/main.go" to "store"
    And the connection from "cmd/main.go" to "store" carries "import" dependencies

  Scenario: An import of a Go module's root package ends at the repository root
    Given a Go module "example.com/shop" at "."
    And a source file "shop.go" containing:
      """
      package shop

      func Open() {}
      """
    And a source file "cmd/main.go" containing:
      """
      package main

      import "example.com/shop"
      """
    When the project is inspected
    And the boundaries are viewed
    And every boundary is opened
    Then a connection goes from "cmd/main.go" to "."
    And the connection from "cmd/main.go" to "." carries "import" dependencies

  Scenario: A declared dependency runs from the manifest to the marked directory in every ecosystem
    Given a Rust package "app" at "crates/app" depending on "engine" at "crates/engine"
    And a Rust package "engine" at "crates/engine"
    And a Go module "example.com/api" at "services/api" depending on "example.com/auth"
    And a Go module "example.com/auth" at "services/auth"
    And an npm package "@acme/web" at "packages/web" depending on "@acme/ui"
    And an npm package "@acme/ui" at "packages/ui"
    And a Python package "acme-reports" at "python/reports" depending on "acme-storage"
    And a Python package "acme-storage" at "python/storage"
    And a Bazel package at "bazel/app" depending on "//bazel/lib"
    And a Bazel package at "bazel/lib"
    When the project is inspected
    And the boundaries are viewed
    And every boundary is opened
    Then the connection from "crates/app/Cargo.toml" to "crates/engine" carries "declared" dependencies
    And the connection from "services/api/go.mod" to "services/auth" carries "declared" dependencies
    And the connection from "packages/web/package.json" to "packages/ui" carries "declared" dependencies
    And the connection from "python/reports/pyproject.toml" to "python/storage" carries "declared" dependencies
    And the connection from "bazel/app/BUILD.bazel" to "bazel/lib" carries "declared" dependencies

  Scenario: Every section of a Cargo manifest declares a dependency alike
    Given a source file "Cargo.toml" containing:
      """
      [workspace]
      members = ["crates/*"]

      [workspace.dependencies]
      engine = { path = "crates/engine" }
      """
    And a source file "crates/app/Cargo.toml" containing:
      """
      [package]
      name = "app"

      [dependencies]
      engine = { workspace = true }

      [dev-dependencies]
      fixtures = { path = "../fixtures" }

      [build-dependencies]
      codegen = { path = "../codegen" }

      [target.'cfg(unix)'.dependencies]
      sys = { path = "../sys" }
      """
    And a Rust package "engine" at "crates/engine"
    And a Rust package "fixtures" at "crates/fixtures"
    And a Rust package "codegen" at "crates/codegen"
    And a Rust package "sys" at "crates/sys"
    When the project is inspected
    And the boundaries are viewed
    And every boundary is opened
    Then the connection from "crates/app/Cargo.toml" to "crates/engine" carries "declared" dependencies
    And the connection from "crates/app/Cargo.toml" to "crates/fixtures" carries "declared" dependencies
    And the connection from "crates/app/Cargo.toml" to "crates/codegen" carries "declared" dependencies
    And the connection from "crates/app/Cargo.toml" to "crates/sys" carries "declared" dependencies

  Scenario: Every section of a package.json declares a dependency alike
    Given a source file "packages/web/package.json" containing:
      """
      {
        "name": "@acme/web",
        "devDependencies": { "@acme/testing": "*" },
        "peerDependencies": { "@acme/ui": "*" },
        "optionalDependencies": { "@acme/icons": "*" }
      }
      """
    And an npm package "@acme/testing" at "packages/testing"
    And an npm package "@acme/ui" at "packages/ui"
    And an npm package "@acme/icons" at "packages/icons"
    When the project is inspected
    And the boundaries are viewed
    And every boundary is opened
    Then the connection from "packages/web/package.json" to "packages/testing" carries "declared" dependencies
    And the connection from "packages/web/package.json" to "packages/ui" carries "declared" dependencies
    And the connection from "packages/web/package.json" to "packages/icons" carries "declared" dependencies

  Scenario: A package named in two sections of one manifest is one declared dependency
    Given a source file "crates/app/Cargo.toml" containing:
      """
      [package]
      name = "app"

      [dependencies]
      engine = { path = "../engine" }

      [dev-dependencies]
      engine = { path = "../engine", features = ["testing"] }
      """
    And a Rust package "engine" at "crates/engine"
    And a source file "packages/web/package.json" containing:
      """
      {
        "name": "@acme/web",
        "dependencies": { "@acme/ui": "*" },
        "peerDependencies": { "@acme/ui": "*" }
      }
      """
    And an npm package "@acme/ui" at "packages/ui"
    When the project is inspected
    And the boundaries are viewed
    And every boundary is opened
    Then the connection from "crates/app/Cargo.toml" to "crates/engine" carries "declared" dependencies
    And the connection from "packages/web/package.json" to "packages/ui" carries "declared" dependencies
    And the reading declares no gaps

  Scenario: A manifest dependency no code exercises still draws its connection
    Given a Rust package "app" at "crates/app" depending on "engine" at "crates/engine"
    And a source file "crates/app/src/lib.rs" containing:
      """
      pub fn run() {}
      """
    And a Rust package "engine" at "crates/engine"
    And a source file "crates/engine/src/lib.rs" containing:
      """
      pub fn start() {}
      """
    When the project is inspected
    And the boundaries are viewed
    And the boundary "crates" is expanded
    Then the connection from "crates/app" to "crates/engine" carries "declared" dependencies

  Scenario: An import and a declared dependency between two closed directories draw as one arrow carrying both
    Given a Rust package "app" at "crates/app" depending on "engine" at "crates/engine"
    And a source file "crates/app/src/lib.rs" containing:
      """
      use engine::Engine;
      """
    And a Rust package "engine" at "crates/engine"
    And a source file "crates/engine/src/lib.rs" containing:
      """
      pub struct Engine;
      """
    When the project is inspected
    And the boundaries are viewed
    And the boundary "crates" is expanded
    Then the connection from "crates/app" to "crates/engine" carries "declared, import" dependencies

  Scenario: With one kind of dependency switched off the arrow carries the other alone
    Given an npm package "@acme/app" at "packages/app" depending on "@acme/core"
    And a source file "packages/app/index.ts" containing:
      """
      import { start } from "@acme/core";
      """
    And an npm package "@acme/core" at "packages/core"
    And a source file "packages/core/index.ts" containing:
      """
      export function start() {}
      """
    When the project is inspected
    And the boundaries are viewed
    And the boundary "packages" is expanded
    And the imports of "TypeScript" are switched off
    Then the connection from "packages/app" to "packages/core" carries "declared" dependencies
    When the imports of "TypeScript" are switched on
    And the declared dependencies of "TypeScript" are switched off
    Then the connection from "packages/app" to "packages/core" carries "import" dependencies

  Scenario: A manifest depending on the package at the repository root points at the root's frame while it is open
    Given a Rust package "acme" at "."
    And a Rust package "acme-cli" at "crates/cli" depending on "acme" at "."
    When the project is inspected
    And the boundaries are viewed
    Then a connection goes from "crates/cli" to "."
    When the boundary "." is collapsed
    Then the picture draws no connections

  Scenario: A Go file importing the package of an enclosing directory points at that directory's frame while it is open
    Given a Go module "example.com/shop" at "."
    And a source file "api/api.go" containing:
      """
      package api

      func Serve() {}
      """
    And a source file "api/v1/handler.go" containing:
      """
      package v1

      import "example.com/shop/api"
      """
    When the project is inspected
    And the boundaries are viewed
    Then the picture draws no connections
    When the boundary "api" is expanded
    Then a connection goes from "api/v1" to "api"
    When the boundary "api" is collapsed
    Then the picture draws no connections

  Scenario: A package name two npm packages share draws no arrow and declares a gap at each manifest
    Given an npm package "@acme/util" at "first/util"
    And an npm package "@acme/util" at "second/util"
    And an npm package "@acme/app" at "app" depending on "@acme/util"
    And a source file "app/index.ts" containing:
      """
      import { help } from "@acme/util";
      """
    When the project is inspected
    And the boundaries are viewed
    And every boundary is opened
    Then the picture draws no connections
    And the reading declares a gap in "first/util/package.json"
    And the reading declares a gap in "second/util/package.json"

  Scenario: A crate name two Rust packages share draws no arrow for an import and declares a gap at each manifest
    Given a Rust package "util" at "first/util"
    And a source file "first/util/src/lib.rs" containing:
      """
      pub fn help() {}
      """
    And a Rust package "util" at "second/util"
    And a source file "second/util/src/lib.rs" containing:
      """
      pub fn help() {}
      """
    And a Rust package "app" at "app"
    And a source file "app/src/lib.rs" containing:
      """
      use util::help;
      """
    When the project is inspected
    And the boundaries are viewed
    And every boundary is opened
    Then the picture draws no connections
    And the reading declares a gap in "first/util/Cargo.toml"
    And the reading declares a gap in "second/util/Cargo.toml"

  Scenario: A module path two Go modules share draws no arrow for a require and declares a gap at each manifest
    Given a Go module "example.com/util" at "first/util"
    And a Go module "example.com/util" at "second/util"
    And a Go module "example.com/app" at "app" depending on "example.com/util"
    When the project is inspected
    And the boundaries are viewed
    And every boundary is opened
    Then the picture draws no connections
    And the reading declares a gap in "first/util/go.mod"
    And the reading declares a gap in "second/util/go.mod"

  Scenario: Two packages of one name nothing refers to declare no gap
    Given a Go module "example.com/util" at "first/util"
    And a Go module "example.com/util" at "second/util"
    And an npm package "@acme/util" at "first/util"
    And an npm package "@acme/util" at "second/util"
    When the project is inspected
    Then the reading declares no gaps

  Scenario: A dependency on a registry package draws nothing
    Given an npm package "@acme/app" at "app" depending on "left-pad"
    And a source file "app/index.ts" containing:
      """
      import pad from "left-pad";
      """
    And an npm package "@acme/core" at "core"
    And a source file "core/index.ts" containing:
      """
      export function start() {}
      """
    And a source file "app/Cargo.toml" containing:
      """
      [package]
      name = "app"

      [dependencies]
      serde = "1"
      """
    And a source file "app/src/lib.rs" containing:
      """
      use serde::Serialize;
      """
    When the project is inspected
    And the boundaries are viewed
    And every boundary is opened
    Then the picture draws no connections

  Scenario: A Bazel label naming a file of another package ends at the file
    Given a Bazel package at "app" depending on "//schemas:order.json"
    And a Bazel package at "schemas"
    And a source file "schemas/order.json" containing:
      """
      {}
      """
    When the project is inspected
    And the boundaries are viewed
    And every boundary is opened
    Then a connection goes from "app/BUILD.bazel" to "schemas/order.json"
    And the connection from "app/BUILD.bazel" to "schemas/order.json" carries "declared" dependencies
    And no connection goes from "app/BUILD.bazel" to "schemas"

  Scenario: A load in a BUILD file ends at the declaration the loaded .bzl file shows
    Given a Bazel package at "tools"
    And a source file "tools/defs.bzl" containing:
      """
      def lint(name):
          native.filegroup(name = name)
      """
    And a source file "app/BUILD.bazel" containing:
      """
      load("//tools:defs.bzl", "lint")

      lint(name = "check")
      """
    When the project is inspected
    And the boundaries are viewed
    And every boundary is opened
    Then a connection goes from "app/BUILD.bazel" to "lint in tools/defs.bzl"
    And the connection from "app/BUILD.bazel" to "lint in tools/defs.bzl" carries "import" dependencies
    And no connection goes from "app/BUILD.bazel" to "tools/defs.bzl"

  Scenario: A relative Python import resolves from the directory of the importing file
    Given a source file "shop/cart.py" containing:
      """
      from .pricing import total
      """
    And a source file "shop/pricing.py" containing:
      """
      def total():
          return 0
      """
    When the project is inspected
    And the boundaries are viewed
    And every boundary is opened
    Then a connection goes from "shop/cart.py" to "total in shop/pricing.py"
    And the connection from "shop/cart.py" to "total in shop/pricing.py" carries "import" dependencies

  Scenario: An absolute Python import resolves from the src directory beside a pyproject.toml
    Given a Python package "acme-billing" at "billing"
    And a source file "billing/src/acme_billing/cli.py" containing:
      """
      from acme_billing.invoices import issue
      """
    And a source file "billing/src/acme_billing/invoices.py" containing:
      """
      def issue():
          pass
      """
    When the project is inspected
    And the boundaries are viewed
    And every boundary is opened
    Then a connection goes from "billing/src/acme_billing/cli.py" to "issue in billing/src/acme_billing/invoices.py"

  Scenario: A Python import a module of its own project answers ends there although another project has one of the same name
    Given a Python package "alpha" at "alpha"
    And a source file "alpha/main.py" containing:
      """
      from utils import helper
      """
    And a source file "alpha/utils.py" containing:
      """
      def helper():
          pass
      """
    And a Python package "beta" at "beta"
    And a source file "beta/utils.py" containing:
      """
      def helper():
          pass
      """
    When the project is inspected
    And the boundaries are viewed
    And every boundary is opened
    Then a connection goes from "alpha/main.py" to "helper in alpha/utils.py"
    And no connection goes from "alpha/main.py" to "helper in beta/utils.py"
    And the reading declares no gaps

  Scenario: A Python import two projects answer alike draws no connection and declares a gap at the importing file
    Given a Python package "alpha" at "alpha"
    And a source file "alpha/utils.py" containing:
      """
      def helper():
          pass
      """
    And a Python package "beta" at "beta"
    And a source file "beta/utils.py" containing:
      """
      def helper():
          pass
      """
    And a source file "scripts/run.py" containing:
      """
      from utils import helper
      """
    When the project is inspected
    And the boundaries are viewed
    And every boundary is opened
    Then the picture draws no connections
    And the reading declares a gap in "scripts/run.py"

  Scenario: A Python import through an __init__.py that passes a name on ends at the declaration behind it
    Given a source file "app.py" containing:
      """
      from shop import total
      """
    And a source file "shop/__init__.py" containing:
      """
      from .pricing import total
      """
    And a source file "shop/pricing.py" containing:
      """
      def total():
          return 0
      """
    When the project is inspected
    And the boundaries are viewed
    And every boundary is opened
    Then a connection goes from "app.py" to "total in shop/pricing.py"
    And no connection goes from "app.py" to "shop"
    And no connection goes from "app.py" to "shop/__init__.py"
