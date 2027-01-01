{
  description = "Monip — open source, Brazilian-first personal finance app";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs = { self, nixpkgs }:
    let
      systems = [ "x86_64-linux" "aarch64-linux" ];
      forEachSystem = f:
        nixpkgs.lib.genAttrs systems (system: f nixpkgs.legacyPackages.${system});
    in {
      devShells = forEachSystem (pkgs: {
        default = pkgs.mkShell {
          # tokei / rust-code-analysis / cargo-llvm-cov / cargo-audit are the tools
          # the mido ladder measures and audits with; cargo-mutants is there for
          # when the (currently waived) mutation gate is re-enabled.
          packages = with pkgs; [
            cargo
            rustc
            rustfmt
            clippy
            tokei
            rust-code-analysis
            cargo-llvm-cov
            cargo-mutants
            cargo-audit
            llvmPackages.llvm
            nodejs
            # Desktop shell (src-tauri) system libraries: Tauri/wry links
            # WebKitGTK 4.1 + GTK 3 at build time. patchelf is what the
            # AppImage bundler (linuxdeploy) drives when bundling.
            pkg-config
            webkitgtk_4_1
            gtk3
            libsoup_3
            gdk-pixbuf
            patchelf
          ];

          # cargo-llvm-cov looks for llvm-tools-preview inside the toolchain;
          # nix ships those tools separately, so point it at them.
          shellHook = ''
            export LLVM_COV="${pkgs.llvmPackages.llvm}/bin/llvm-cov"
            export LLVM_PROFDATA="${pkgs.llvmPackages.llvm}/bin/llvm-profdata"
          '';
        };
      });
    };
}
