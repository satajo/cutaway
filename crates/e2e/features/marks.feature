Feature: Marks say which directories are packages

  A manifest declaring a package marks the directory it stands in, under the
  package's name and the kind of package its ecosystem calls it. A mark is a
  fact about a directory and nothing more: it never names the box, never
  reshapes the tree, and never competes with another mark on the same
  directory. A module gets no mark, because the name of its file or
  directory already says it.

  Scenario: Every package a manifest declares marks the directory of its manifest
    Given a Rust package "acme-engine" at "engine"
    And a Go module "example.com/server" at "server"
    And an npm package "@acme/web" at "web"
    When the project is inspected
    And the boundaries are viewed
    Then the boundary "engine" carries the marks "rust crate acme-engine"
    And the boundary "server" carries the marks "go module example.com/server"
    And the boundary "web" carries the marks "npm package @acme/web"
    And the boundary "." carries no marks

  Scenario: A directory holding manifests of two ecosystems carries both marks and stays as it is on disk
    Given a Rust package "app-rs" at "app"
    And an npm package "app-ts" at "app"
    And a source file "app/notes.txt" containing:
      """
      Remember the demo.
      """
    When the project is inspected
    And the boundaries are viewed
    And every boundary is opened
    Then the boundary "app" carries the marks "rust crate app-rs, npm package app-ts"
    And the boundary "app" is drawn as "app"
    And the boundaries are "., app, app/Cargo.toml, app/notes.txt, app/package.json"
    And the boundary "app" contains "app/Cargo.toml"
    And the boundary "app" contains "app/package.json"
    And the boundary "app" contains "app/notes.txt"

  Scenario: A Rust module directory carries no mark
    Given a Rust package "engine" at "."
    And a source file "src/lib.rs" containing:
      """
      pub mod physics;
      """
    And a source file "src/physics.rs" containing:
      """
      pub mod forces;
      """
    And a source file "src/physics/forces.rs" containing:
      """
      pub fn apply() {}
      """
    When the project is inspected
    And the boundaries are viewed
    And every boundary is opened
    Then the boundary "." carries the marks "rust crate engine"
    And the boundary "src" carries no marks
    And the boundary "src/physics" carries no marks

  Scenario: A Go package directory inside a module carries no mark
    Given a Go module "example.com/server" at "."
    And a source file "main.go" containing:
      """
      package main

      func main() {}
      """
    And a source file "handlers/handlers.go" containing:
      """
      package handlers

      func Serve() {}
      """
    When the project is inspected
    And the boundaries are viewed
    And every boundary is opened
    Then the boundary "." carries the marks "go module example.com/server"
    And the boundary "handlers" carries no marks

  Scenario: A manifest declaring only a workspace marks nothing
    Given a source file "Cargo.toml" containing:
      """
      [workspace]
      members = ["crates/engine"]
      """
    And a Rust package "acme-engine" at "crates/engine"
    When the project is inspected
    And the boundaries are viewed
    Then the boundary "." carries no marks
    And the boundary "crates/engine" carries the marks "rust crate acme-engine"

  Scenario: A mark never takes the place of the box's name
    Given a Rust package "acme-engine" at "crates/engine"
    And a Rust package "acme-app" at "crates/app"
    When the project is inspected
    And the boundaries are viewed
    And every boundary is opened
    Then the boundary "crates/engine" is drawn as "engine"
    And the boundary "crates/engine" carries the marks "rust crate acme-engine"
    And the boundary "crates/app" is drawn as "app"

  Scenario: A folded box shows the marks of its chain
    Given a Go module "example.com/tools" at "tools/lint"
    And a source file "README.md" containing:
      """
      About the tools.
      """
    When the project is inspected
    And the boundaries are viewed
    Then the boundary "tools" is drawn as "tools/lint"
    And the boundary "tools" carries the marks "go module example.com/tools"
    And the boundary "tools/lint" carries the marks "go module example.com/tools"

  Scenario: A Bazel package is marked by its label and a Bazel module by its name
    Given a Bazel module "acme" at "."
    And a Bazel package at "."
    And a Bazel package at "tools/lint"
    And a Bazel package at "web"
    When the project is inspected
    And the boundaries are viewed
    Then the boundary "." carries the marks "bazel module acme, bazel package //"
    And the boundary "tools/lint" carries the marks "bazel package //tools/lint"
    And the boundary "web" carries the marks "bazel package //web"

  Scenario: A Python package marks the directory of its pyproject.toml while a module directory carries no mark
    Given a Python package "acme-billing" at "billing"
    And a source file "billing/src/acme_billing/__init__.py" containing:
      """
      from .invoices import issue
      """
    And a source file "billing/src/acme_billing/invoices.py" containing:
      """
      def issue():
          pass
      """
    When the project is inspected
    And the boundaries are viewed
    And every boundary is opened
    Then the boundary "billing" carries the marks "python package acme-billing"
    And the boundary "billing/src" carries no marks
    And the boundary "billing/src/acme_billing" carries no marks

  Scenario: A directory that is a Bazel package and a Python package carries both marks
    Given a Bazel package at "services/api"
    And a Python package "acme-api" at "services/api"
    And a Bazel package at "services/auth"
    When the project is inspected
    And the boundaries are viewed
    And every boundary is opened
    Then the boundary "services/api" carries the marks "bazel package //services/api, python package acme-api"
    And the boundary "services/auth" carries the marks "bazel package //services/auth"
