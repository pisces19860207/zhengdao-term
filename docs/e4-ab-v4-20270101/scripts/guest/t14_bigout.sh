#!/bin/sh
O=/workspace/e4abv2/out
mkdir -p $O
seq 1 100000 | tee $O/big_tee.txt | cat
echo "BIGOUT_PIPE_RC=$?"
wc -l $O/big_tee.txt
sha256sum $O/big_tee.txt
echo BIGOUT_DONE
