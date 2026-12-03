Feature: Switching what the analyzers add

  The directory tree is the structure of the picture; what the analyzers
  read is detail over it. Every analyzer's results come in six kinds - its
  marks, its declared dependencies, its imports, its types, its functions,
  its inline modules - and each kind of each analyzer switches on and off by
  itself, so a reader can shift between layers of detail: the package graph
  of one ecosystem without the imports of every language drawn over it.
  A whole analyzer switches in one act, and so does one kind across every
  analyzer. Only an analyzer that found something offers switches, and
  everything starts switched on.

  A switched-off declaration draws no box: what it holds stands in the box
  above it, and its dependencies climb there. Directories and files are the
  tree itself and switch with nothing. What a plan adds belongs to no
  analyzer, so no switch hides it.

  Scenario: Everything an analyzer adds starts switched on
    Given a Rust package "app" at "crates/app" depending on "engine" at "crates/engine"
    And a source file "crates/app/src/lib.rs" containing:
      """
      use engine::Engine;

      pub mod wiring {}
      """
    And a Rust package "engine" at "crates/engine"
    And a source file "crates/engine/src/lib.rs" containing:
      """
      pub struct Engine;

      pub fn start() {}
      """
    When the project is inspected
    And the boundaries are viewed
    And every boundary is opened
    Then the boundary "crates/engine" carries the marks "rust crate engine"
    And the boundaries include "Engine in crates/engine/src/lib.rs"
    And the boundaries include "start in crates/engine/src/lib.rs"
    And the boundaries include "wiring in crates/app/src/lib.rs"
    And the connection from "crates/app/Cargo.toml" to "crates/engine" carries "declared" dependencies
    And the connection from "crates/app/src/lib.rs" to "Engine in crates/engine/src/lib.rs" carries "import" dependencies

  Scenario: The marks of one analyzer switch off while another analyzer's marks stay
    Given a Rust package "tools" at "tools"
    And an npm package "@acme/tools" at "tools"
    When the project is inspected
    And the boundaries are viewed
    Then the boundary "tools" carries the marks "rust crate tools, npm package @acme/tools"
    When the marks of "Rust" are switched off
    Then the boundary "tools" carries the marks "npm package @acme/tools"

  Scenario: The imports of one analyzer switch off while its declared dependencies stay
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
    When the imports of "Rust" are switched off
    Then the connection from "crates/app" to "crates/engine" carries "declared" dependencies

  Scenario: The declared dependencies of one analyzer switch off while its imports stay
    Given an npm package "@acme/app" at "packages/app" depending on "@acme/core"
    And a source file "packages/app/index.ts" containing:
      """
      import { boot } from "../core/index";
      """
    And an npm package "@acme/core" at "packages/core"
    And a source file "packages/core/index.ts" containing:
      """
      export function boot() {}
      """
    When the project is inspected
    And the boundaries are viewed
    And the boundary "packages" is expanded
    Then the connection from "packages/app" to "packages/core" carries "declared, import" dependencies
    When the declared dependencies of "TypeScript" are switched off
    Then the connection from "packages/app" to "packages/core" carries "import" dependencies

  Scenario: With types off a type's methods stand directly in its file and keep their arrows
    Given a Rust package "app" at "."
    And a source file "src/lib.rs" containing:
      """
      pub mod config;
      pub mod store;
      """
    And a source file "src/config.rs" containing:
      """
      pub struct Config;

      impl Config {
          pub fn load() {
              crate::store::read();
          }
      }
      """
    And a source file "src/store.rs" containing:
      """
      pub fn read() {}
      """
    When the project is inspected
    And the boundaries are viewed
    And every boundary is opened
    Then the boundary "Config in src/config.rs" contains "Config::load in src/config.rs"
    When the types of "Rust" are switched off
    Then the boundaries do not include "Config in src/config.rs"
    And the boundary "src/config.rs" contains "Config::load in src/config.rs"
    And a connection goes from "Config::load in src/config.rs" to "read in src/store.rs"

  Scenario: With functions off a type speaks for its methods
    Given a Rust package "app" at "."
    And a source file "src/lib.rs" containing:
      """
      pub mod config;
      pub mod store;
      """
    And a source file "src/config.rs" containing:
      """
      pub struct Config;

      impl Config {
          pub fn load() {
              crate::store::read();
          }
      }
      """
    And a source file "src/store.rs" containing:
      """
      pub fn read() {}
      """
    When the project is inspected
    And the boundaries are viewed
    And every boundary is opened
    Then a connection goes from "Config::load in src/config.rs" to "read in src/store.rs"
    When the functions of "Rust" are switched off
    Then the boundaries do not include "Config::load in src/config.rs"
    And the boundaries do not include "read in src/store.rs"
    And a connection goes from "Config in src/config.rs" to "src/store.rs"

  Scenario: With functions off a call between functions runs between their files
    Given a Go module "example.com/app" at "app"
    And a source file "app/app.go" containing:
      """
      package app

      import "example.com/engine"

      func Start() { engine.Run() }
      """
    And a Go module "example.com/engine" at "engine"
    And a source file "engine/engine.go" containing:
      """
      package engine

      func Run() {}
      """
    When the project is inspected
    And the boundaries are viewed
    And every boundary is opened
    Then a connection goes from "Start in app/app.go" to "Run in engine/engine.go"
    When the functions of "Go" are switched off
    Then the boundaries do not include "Run in engine/engine.go"
    And the boundaries do not include "Start in app/app.go"
    And a connection goes from "app/app.go" to "engine/engine.go"

  Scenario: With inline modules off the dependencies of a module start at its file
    Given a Rust package "app" at "."
    And a source file "src/lib.rs" containing:
      """
      pub mod store;

      pub mod wiring {
          pub fn drive() {
              crate::store::read();
          }
      }
      """
    And a source file "src/store.rs" containing:
      """
      pub fn read() {}
      """
    When the project is inspected
    And the boundaries are viewed
    And every boundary is opened
    Then a connection goes from "wiring in src/lib.rs" to "read in src/store.rs"
    When the modules of "Rust" are switched off
    Then the boundaries do not include "wiring in src/lib.rs"
    And a connection goes from "src/lib.rs" to "read in src/store.rs"

  Scenario: Switching an analyzer off takes everything it added and leaves the tree whole
    Given a Rust package "engine" at "engine" depending on "physics" at "physics"
    And a source file "engine/src/lib.rs" containing:
      """
      use physics::Body;

      pub struct Engine;
      """
    And a Rust package "physics" at "physics"
    And a source file "physics/src/lib.rs" containing:
      """
      pub struct Body;
      """
    And a Go module "example.com/server" at "server"
    And a source file "server/server.go" containing:
      """
      package server

      func Serve() {}
      """
    When the project is inspected
    And the boundaries are viewed
    And every boundary is opened
    And the analyzer "Rust" is switched off
    Then the boundaries are "., engine, engine/Cargo.toml, engine/src, engine/src/lib.rs, physics, physics/Cargo.toml, physics/src, physics/src/lib.rs, server, server/go.mod, server/server.go, Serve in server/server.go"
    And the boundary "engine" carries no marks
    And the boundary "server" carries the marks "go module example.com/server"
    And no connection goes from "engine/Cargo.toml" to "physics"
    And no connection goes from "engine/src/lib.rs" to "physics/src/lib.rs"

  Scenario: What an analyzer switched off could not read is not declared
    Given a Rust package "engine" at "engine"
    And a source file "engine/src/lib.rs" containing:
      """
      pub struct Force;

      pub fn apply( {
      """
    And a Go module "example.com/server" at "server"
    And a source file "server/server.go" containing:
      """
      package server

      func Serve( {
      """
    When the project is inspected
    And the boundaries are viewed
    Then the reading declares a gap in "engine/src/lib.rs"
    And the reading declares a gap in "server/server.go"
    When the analyzer "Rust" is switched off
    Then the reading declares no gap in "engine/src/lib.rs"
    And the reading declares a gap in "server/server.go"
    When the analyzer "Rust" is switched on
    Then the reading declares a gap in "engine/src/lib.rs"

  Scenario: One kind switches across every analyzer in one act
    Given a Rust package "engine" at "engine"
    And a source file "engine/src/lib.rs" containing:
      """
      pub struct Engine;

      pub fn start() {}
      """
    And a Go module "example.com/server" at "server"
    And a source file "server/server.go" containing:
      """
      package server

      type Server struct{}

      func Serve() {}
      """
    When the project is inspected
    And the boundaries are viewed
    And every boundary is opened
    And the functions of every analyzer are switched off
    Then the boundaries do not include "start in engine/src/lib.rs"
    And the boundaries do not include "Serve in server/server.go"
    And the boundaries include "Engine in engine/src/lib.rs"
    And the boundaries include "Server in server/server.go"

  Scenario: With every analyzer off the boxes are exactly the tree
    Given a Rust package "engine" at "engine"
    And a source file "engine/src/lib.rs" containing:
      """
      pub struct Engine;
      """
    And a Go module "example.com/server" at "server"
    And a source file "server/server.go" containing:
      """
      package server

      func Serve() {}
      """
    And an npm package "@acme/web" at "web"
    And a source file "web/index.ts" containing:
      """
      export function render() {}
      """
    When the project is inspected
    And the boundaries are viewed
    And every boundary is opened
    And the analyzer "Rust" is switched off
    And the analyzer "Go" is switched off
    And the analyzer "TypeScript" is switched off
    Then the boundaries are "., engine, engine/Cargo.toml, engine/src, engine/src/lib.rs, server, server/go.mod, server/server.go, web, web/index.ts, web/package.json"

  Scenario: Only an analyzer that found something offers switches
    Given a Rust package "engine" at "engine"
    And a source file "engine/src/lib.rs" containing:
      """
      pub struct Engine;
      """
    When the project is inspected
    And the boundaries are viewed
    Then the analyzer "Go" cannot be switched
    And the functions of "Rust" cannot be switched
    And the functions of every analyzer cannot be switched
    When the types of "Rust" are switched off
    Then the boundaries do not include "Engine in engine/src/lib.rs"

  Scenario: What a plan adds shows whatever is switched off
    Given a Rust package "engine" at "."
    And a source file "src/lib.rs" containing:
      """
      pub struct Engine;
      """
    When the project is inspected
    And the boundaries are viewed
    And every boundary is opened
    And a "type" named "Planned" is planned inside "src/lib.rs"
    And the types of every analyzer are switched off
    Then the boundaries do not include "Engine in src/lib.rs"
    And the boundary "src/lib.rs" contains "Planned in src/lib.rs"

  Scenario: Switching a kind off and on again restores the picture
    Given a Go module "example.com/server" at "server"
    And a source file "server/server.go" containing:
      """
      package server

      type Server struct{}

      func (s Server) Serve() {}
      """
    When the project is inspected
    And the boundaries are viewed
    And every boundary is opened
    Then the boundaries are "., server, server/go.mod, server/server.go, Server in server/server.go, Server.Serve in server/server.go"
    When the types of "Go" are switched off
    Then the boundaries are "., server, server/go.mod, server/server.go, Server.Serve in server/server.go"
    When the types of "Go" are switched on
    Then the boundaries are "., server, server/go.mod, server/server.go, Server in server/server.go, Server.Serve in server/server.go"

  Scenario: Switching Bazel or Python off takes its marks and connections while the other's stay
    Given a Bazel package at "app" depending on "//lib"
    And a Python package "acme-app" at "app" depending on "acme-lib"
    And a Bazel package at "lib"
    And a Python package "acme-lib" at "lib"
    When the project is inspected
    And the boundaries are viewed
    And every boundary is opened
    And the analyzer "Bazel" is switched off
    Then the boundary "lib" carries the marks "python package acme-lib"
    And no connection goes from "app/BUILD.bazel" to "lib"
    And a connection goes from "app/pyproject.toml" to "lib"
    When the analyzer "Bazel" is switched on
    And the analyzer "Python" is switched off
    Then the boundary "lib" carries the marks "bazel package //lib"
    And a connection goes from "app/BUILD.bazel" to "lib"
    And no connection goes from "app/pyproject.toml" to "lib"
