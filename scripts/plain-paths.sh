# Sourced by the scripts that make packages, from the folder of the repository. Rust writes the place of each source file into
# a program, for its error messages. With this it is not the place on the disk of whoever builds it.
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$HOME=/home"$'\x1f'"--remap-path-prefix=$PWD=/eyeline"
