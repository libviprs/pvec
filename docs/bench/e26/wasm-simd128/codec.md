
running 1 test
test print_the_codec_measurement ... MEASUREMENT-BEGIN
host: wasm32 
| fixture | block kind | codec | blocks | raw bytes | stored bytes | ratio | compress MB/s | decompress MB/s | XXH3 of the stored bytes, % of decode time |
|---|---|---|---|---|---|---|---|---|---|
| plan-like-200k | hot | lz4 | 1173 | 12057624 | 6959379 | 0.577 | 509 | 1064 | 4.9 |
| plan-like-200k | hot | deflate | 1173 | 12057624 | 4119723 | 0.342 | 14 | 276 | 0.8 |
| spline-heavy-20k | hot | lz4 | 40 | 801280 | 164567 | 0.205 | 2037 | 1566 | 2.6 |
| spline-heavy-20k | hot | deflate | 40 | 801280 | 70679 | 0.088 | 38 | 860 | 0.7 |
| spline-heavy-20k | records | lz4 | 19 | 640608 | 245223 | 0.383 | 639 | 1143 | 3.3 |
| spline-heavy-20k | records | deflate | 19 | 640608 | 105197 | 0.164 | 19 | 681 | 0.9 |
| spline-heavy-20k | arena | lz4 | 95 | 2451664 | 898901 | 0.367 | 590 | 1016 | 2.8 |
| spline-heavy-20k | arena | deflate | 95 | 2451664 | 426633 | 0.174 | 19 | 520 | 0.7 |
| with-streams-50k | hot | lz4 | 98 | 2003136 | 412254 | 0.206 | 2043 | 1580 | 2.6 |
| with-streams-50k | hot | deflate | 98 | 2003136 | 182366 | 0.091 | 38 | 819 | 0.6 |
| with-streams-50k | components | lz4 | 1 | 541536 | 233058 | 0.430 | 643 | 1022 | 3.2 |
| with-streams-50k | components | deflate | 1 | 541536 | 115126 | 0.213 | 13 | 586 | 0.9 |
| corpus-r0-open (16 fixtures) | hot | lz4 | 19 | 1904 | 1112 | 0.584 | 306 | 767 | 14.3 |
| corpus-r0-open (16 fixtures) | hot | deflate | 19 | 1904 | 1180 | 0.620 | 11 | 16 | 0.3 |
| corpus-r0-open (16 fixtures) | records | lz4 | 9 | 576 | 332 | 0.576 | 250 | 596 | 14.6 |
| corpus-r0-open (16 fixtures) | records | deflate | 9 | 576 | 321 | 0.557 | 9 | 10 | 0.3 |
| corpus-r0-open (16 fixtures) | arena | lz4 | 45 | 3440 | 1942 | 0.565 | 263 | 636 | 11.6 |
| corpus-r0-open (16 fixtures) | arena | deflate | 45 | 3440 | 1598 | 0.465 | 10 | 13 | 0.2 |
| corpus-r0-open (16 fixtures) | components | lz4 | 1 | 104 | 91 | 0.875 | 284 | 770 | 17.0 |
| corpus-r0-open (16 fixtures) | components | deflate | 1 | 104 | 68 | 0.654 | 11 | 16 | 0.4 |

REVERSAL-CHECK (the three generated fixtures) under: the worst XXH3 share is 4.9% of decode time (plan-like-200k hot lz4), threshold 25%
REVERSAL-CHECK (all rows, tiny corpus blocks too) under: the worst XXH3 share is 17.0% of decode time (corpus-r0-open (16 fixtures) components lz4), threshold 25%
| hash | MB/s over the largest fixture |
|---|---|
| XXH3-64 | 13623 |
| SHA-256 (the safe implementation in `integrity.rs`) | 165 |

MEASUREMENT-END
ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 33.34s

