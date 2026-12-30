fn main() {
    // An extension module leaves Python's symbols undefined; the host process (Fusion) provides them.
    pyo3_build_config::add_extension_module_link_args();
}
