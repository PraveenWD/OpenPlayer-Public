# Cargo uses ASCII unit separators between encoded flags. Spaces inside
# profile directories must stay part of a single remap argument.
$separator = [char]31
$flags = if ($env:CARGO_ENCODED_RUSTFLAGS) {
    $env:CARGO_ENCODED_RUSTFLAGS -split $separator
} else {
    $env:RUSTFLAGS -split ' +' | Where-Object { $_ }
}
$paths = @($env:USERPROFILE,$env:CARGO_HOME) | Where-Object { $_ } | Select-Object -Unique
$remap = foreach ($path in $paths) { "--remap-path-prefix=$path=/build" }
(@($flags) + @($remap) | Where-Object { $_ }) -join $separator
