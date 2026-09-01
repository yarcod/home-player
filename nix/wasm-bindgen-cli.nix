# Pinned to match `wasm-bindgen` in web/Cargo.lock. Trunk aborts when the CLI
# and the crate disagree, and nixpkgs currently ships 0.2.121.
#
# To bump: change `version`, set both hashes to `lib.fakeHash`, run
# `nix build .#web`, and copy the "got:" values from the two failures.
{
  buildWasmBindgenCli,
  fetchCrate,
  rustPlatform,
}:
let
  version = "0.2.125";
  src = fetchCrate {
    pname = "wasm-bindgen-cli";
    inherit version;
    hash = "sha256-zRawtjxMOdTMX+mZaiNR3YYfTiZJhf9qj7kXSSeMxrc=";
  };
in
buildWasmBindgenCli {
  inherit src version;
  cargoDeps = rustPlatform.fetchCargoVendor {
    inherit src;
    pname = "wasm-bindgen-cli";
    inherit version;
    hash = "sha256-aZCfgR23Qb0Pn4Mm4ToMtuuRQqSJjXCR9li/VvP5CTM=";
  };
}
