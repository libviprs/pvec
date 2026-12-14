
running 1 test
MEASUREMENT-BEGIN
host: aarch64 linux
| fixture | block kind | codec | blocks | raw bytes | stored bytes | ratio | compress MB/s | decompress MB/s | XXH3 of the stored bytes, % of decode time |
|---|---|---|---|---|---|---|---|---|---|
| plan-like-200k | hot | lz4 | 1173 | 12057624 | 6959379 | 0.577 | 707 | 2191 | 35.2 |
| plan-like-200k | hot | deflate | 1173 | 12057624 | 4119723 | 0.342 | 25 | 428 | 4.1 |
| spline-heavy-20k | hot | lz4 | 40 | 801280 | 164567 | 0.205 | 2951 | 1489 | 8.5 |
| spline-heavy-20k | hot | deflate | 40 | 801280 | 70679 | 0.088 | 70 | 1377 | 3.4 |
| spline-heavy-20k | records | lz4 | 19 | 640608 | 245223 | 0.383 | 1030 | 3111 | 32.8 |
| spline-heavy-20k | records | deflate | 19 | 640608 | 105197 | 0.164 | 35 | 1091 | 5.0 |
| spline-heavy-20k | arena | lz4 | 95 | 2451664 | 886206 | 0.361 | 854 | 2389 | 23.8 |
| spline-heavy-20k | arena | deflate | 95 | 2451664 | 426633 | 0.174 | 34 | 804 | 3.8 |
| with-streams-50k | hot | lz4 | 98 | 2003136 | 412254 | 0.206 | 2922 | 1484 | 8.4 |
| with-streams-50k | hot | deflate | 98 | 2003136 | 182366 | 0.091 | 68 | 1320 | 3.4 |
| with-streams-50k | components | lz4 | 1 | 541536 | 233045 | 0.430 | 949 | 2851 | 33.7 |
| with-streams-50k | components | deflate | 1 | 541536 | 115126 | 0.213 | 24 | 907 | 5.3 |
| corpus-r0-open (16 fixtures) | hot | lz4 | 19 | 1904 | 1112 | 0.584 | 332 | 1114 | 5.3 |
| corpus-r0-open (16 fixtures) | hot | deflate | 19 | 1904 | 1180 | 0.620 | 15 | 36 | 0.2 |
| corpus-r0-open (16 fixtures) | records | lz4 | 9 | 576 | 332 | 0.576 | 275 | 890 | 6.0 |
| corpus-r0-open (16 fixtures) | records | deflate | 9 | 576 | 321 | 0.557 | 11 | 24 | 0.2 |
| corpus-r0-open (16 fixtures) | arena | lz4 | 45 | 3440 | 1942 | 0.565 | 284 | 816 | 4.1 |
| corpus-r0-open (16 fixtures) | arena | deflate | 45 | 3440 | 1598 | 0.465 | 13 | 30 | 0.1 |
| corpus-r0-open (16 fixtures) | components | lz4 | 1 | 104 | 91 | 0.875 | 342 | 1182 | 5.7 |
| corpus-r0-open (16 fixtures) | components | deflate | 1 | 104 | 68 | 0.654 | 14 | 36 | 0.2 |

REVERSAL-CHECK (the three generated fixtures) OVER: the worst XXH3 share is 35.2% of decode time (plan-like-200k hot lz4), threshold 25%
REVERSAL-CHECK (all rows, tiny corpus blocks too) OVER: the worst XXH3 share is 35.2% of decode time (plan-like-200k hot lz4), threshold 25%
| hash | MB/s over the largest fixture |
|---|---|
| XXH3-64 | 3637 |
| SHA-256 (the safe implementation in `integrity.rs`) | 196 |

MEASUREMENT-END
.
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 32.46s

