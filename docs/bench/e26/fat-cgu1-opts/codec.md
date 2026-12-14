
running 1 test
MEASUREMENT-BEGIN
host: aarch64 linux
| fixture | block kind | codec | blocks | raw bytes | stored bytes | ratio | compress MB/s | decompress MB/s | XXH3 of the stored bytes, % of decode time |
|---|---|---|---|---|---|---|---|---|---|
| plan-like-200k | hot | lz4 | 1173 | 12057624 | 6959379 | 0.577 | 599 | 1886 | 11.7 |
| plan-like-200k | hot | deflate | 1173 | 12057624 | 4119723 | 0.342 | 25 | 408 | 1.5 |
| spline-heavy-20k | hot | lz4 | 40 | 801280 | 164567 | 0.205 | 2657 | 1470 | 3.2 |
| spline-heavy-20k | hot | deflate | 40 | 801280 | 70679 | 0.088 | 67 | 1236 | 1.3 |
| spline-heavy-20k | records | lz4 | 19 | 640608 | 245223 | 0.383 | 875 | 2477 | 9.9 |
| spline-heavy-20k | records | deflate | 19 | 640608 | 105197 | 0.164 | 34 | 1013 | 1.8 |
| spline-heavy-20k | arena | lz4 | 95 | 2451664 | 886206 | 0.361 | 726 | 2064 | 7.7 |
| spline-heavy-20k | arena | deflate | 95 | 2451664 | 426633 | 0.174 | 33 | 738 | 1.3 |
| with-streams-50k | hot | lz4 | 98 | 2003136 | 412254 | 0.206 | 2629 | 1467 | 3.2 |
| with-streams-50k | hot | deflate | 98 | 2003136 | 182366 | 0.091 | 66 | 1205 | 1.3 |
| with-streams-50k | components | lz4 | 1 | 541536 | 233045 | 0.430 | 809 | 2305 | 10.1 |
| with-streams-50k | components | deflate | 1 | 541536 | 115126 | 0.213 | 23 | 820 | 1.8 |
| corpus-r0-open (16 fixtures) | hot | lz4 | 19 | 1904 | 1112 | 0.584 | 323 | 1009 | 4.9 |
| corpus-r0-open (16 fixtures) | hot | deflate | 19 | 1904 | 1180 | 0.620 | 13 | 26 | 0.1 |
| corpus-r0-open (16 fixtures) | records | lz4 | 9 | 576 | 332 | 0.576 | 284 | 848 | 5.7 |
| corpus-r0-open (16 fixtures) | records | deflate | 9 | 576 | 321 | 0.557 | 10 | 17 | 0.1 |
| corpus-r0-open (16 fixtures) | arena | lz4 | 45 | 3440 | 1942 | 0.565 | 272 | 797 | 4.0 |
| corpus-r0-open (16 fixtures) | arena | deflate | 45 | 3440 | 1598 | 0.465 | 12 | 23 | 0.1 |
| corpus-r0-open (16 fixtures) | components | lz4 | 1 | 104 | 91 | 0.875 | 329 | 1106 | 6.4 |
| corpus-r0-open (16 fixtures) | components | deflate | 1 | 104 | 68 | 0.654 | 15 | 26 | 0.1 |

REVERSAL-CHECK (the three generated fixtures) under: the worst XXH3 share is 11.7% of decode time (plan-like-200k hot lz4), threshold 25%
REVERSAL-CHECK (all rows, tiny corpus blocks too) under: the worst XXH3 share is 11.7% of decode time (plan-like-200k hot lz4), threshold 25%
| hash | MB/s over the largest fixture |
|---|---|
| XXH3-64 | 9777 |
| SHA-256 (the safe implementation in `integrity.rs`) | 191 |

MEASUREMENT-END
.
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 30.64s

