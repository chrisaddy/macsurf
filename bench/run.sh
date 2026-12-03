#!/bin/sh
# Compares page loads: surfer with blocking, surfer without blocking, and
# Google Chrome. Each run starts cold (no cache). Run it from the source
# folder, after make.
#
# usage: bench/run.sh [rounds]
set -eu
rounds=${1:-3}
out=bench/results-$(date +%Y%m%d-%H%M%S).tsv
bin=target/release/surfer
home=$(mktemp -d "${TMPDIR:-/tmp}/surfer-bench.XXXXXX")
mkdir -p "$home/.surfer"
# Use the block lists of this user, so that the runs need no download.
[ -d "$HOME/.surfer/blocklists" ] && cp -R "$HOME/.surfer/blocklists" "$home/.surfer/"

run_surfer() { # name block
	printf '[defaults]\nephemeral = true\nblock = %s\n' "$2" > "$home/.surfer/config.toml"
	HOME="$home" SURFER_BENCH=bench/urls.txt "$bin" 2>/dev/null |
		awk -v n="$1" -v r="$r" -F'\t' '$1 == "BENCH" && $2 != "done" && $2 != "warning" { print n "\t" r "\t" $2 "\t" $3 }' >> "$out"
}

for r in $(seq 1 "$rounds"); do
	echo "round $r of $rounds"
	run_surfer surfer-block true
	run_surfer surfer-noblock false
	node bench/chrome.mjs bench/urls.txt |
		awk -v r="$r" -F'\t' '$1 == "BENCH" && $2 != "done" { print "chrome\t" r "\t" $2 "\t" $3 }' >> "$out"
done
rm -rf "$home"
echo "results: $out"
node bench/summary.mjs "$out" bench/urls.txt
