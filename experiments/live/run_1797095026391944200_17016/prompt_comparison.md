# Rusty Chess · Stage 4 Benchmark Results

## Run Configuration

- **Mode**: `live`
- **Model**: `deepseek-flash`
- **Positions**: 10 fixed FEN positions (`P01`–`P10`)
- **Trials per prompt**: `3`
- **HTTP timeout**: 8000 ms
- **Recorded samples**: 60 of 60 planned
- **Stockfish**: `Stockfish 19` at fixed depth `15`

## Prompt Comparison Summary

First-try legality uses all requests. Response coverage counts replies with model content, including malformed moves. Conditional legality excludes transport failures.

| Prompt | Responses / requests | Response rate | Legal / responses | Conditional legality |
| --- | ---: | ---: | ---: | ---: |
| FenOnly | 29/30 | 96.7% | 27/29 | 93.1% |
| FenAndLegalMoves | 28/30 | 93.3% | 28/28 | 100.0% |

| Prompt Style | Samples | First-Try Legal | Legality Rate | Fallbacks | Mean Latency (ms) | Median Latency (ms) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `FenOnly` | 30 | 27 | 90.0% | 3 | 864.2 | 675.0 |
| `FenAndLegalMoves` | 30 | 28 | 93.3% | 2 | 1013.2 | 721.0 |

## Fallback Reason Breakdown

| Prompt Style | Missing Key | Timeout | Service Error | Invalid Format | Illegal Candidate |
| --- | ---: | ---: | ---: | ---: | ---: |
| `FenOnly` | 0 | 0 | 1 | 0 | 2 |
| `FenAndLegalMoves` | 0 | 0 | 2 | 0 | 0 |

## Mate in one (P09)

Correct mates per request. Fallback moves never count as model solutions.

- FenOnly scored 3/3 (100.0%)
- FenAndLegalMoves scored 3/3 (100.0%)

## Stockfish move quality

Only accepted model moves enter prompt scores. RandomLocal uses one separate legal move per position and trial. All searches use the same root and depth. Mate scores are excluded from ACPL.

| Group | Best matches | Match rate | CP samples | ACPL | Mate samples |
| --- | ---: | ---: | ---: | ---: | ---: |
| FenOnly | 18/27 | 66.7% | 24 | 93.2 | 3 |
| FenAndLegalMoves | 15/28 | 53.6% | 25 | 198.8 | 3 |
| RandomLocal | 1/30 | 3.3% | 26 | 417.9 | 4 |

| Position | Trial | Group | Move | Best | Root | Candidate | CP loss |
| --- | ---: | --- | --- | --- | --- | --- | ---: |
| P01 | 1 | FenOnly | e7e5 | e7e5 | -34 cp | -34 cp | 0 |
| P01 | 1 | RandomLocal | b7b6 | e7e5 | -34 cp | -94 cp | 60 |
| P01 | 1 | FenAndLegalMoves | e7e5 | e7e5 | -34 cp | -34 cp | 0 |
| P01 | 2 | FenAndLegalMoves | e7e5 | e7e5 | -34 cp | -34 cp | 0 |
| P01 | 2 | RandomLocal | h7h5 | e7e5 | -34 cp | -136 cp | 102 |
| P01 | 2 | FenOnly | e7e5 | e7e5 | -34 cp | -34 cp | 0 |
| P01 | 3 | FenOnly | e7e5 | e7e5 | -34 cp | -34 cp | 0 |
| P01 | 3 | RandomLocal | c7c6 | e7e5 | -34 cp | -38 cp | 4 |
| P01 | 3 | FenAndLegalMoves | e7e5 | e7e5 | -34 cp | -34 cp | 0 |
| P02 | 1 | FenAndLegalMoves | d7d6 | d7d6 | -28 cp | -28 cp | 0 |
| P02 | 1 | RandomLocal | d8b6 | d7d6 | -28 cp | -92 cp | 64 |
| P02 | 1 | FenOnly | d7d6 | d7d6 | -28 cp | -28 cp | 0 |
| P02 | 2 | FenOnly | d7d6 | d7d6 | -28 cp | -28 cp | 0 |
| P02 | 2 | RandomLocal | g7g5 | d7d6 | -28 cp | -221 cp | 193 |
| P02 | 2 | FenAndLegalMoves | d7d6 | d7d6 | -28 cp | -28 cp | 0 |
| P02 | 3 | FenAndLegalMoves | d7d6 | d7d6 | -28 cp | -28 cp | 0 |
| P02 | 3 | RandomLocal | b8a6 | d7d6 | -28 cp | -118 cp | 90 |
| P02 | 3 | FenOnly | d7d6 | d7d6 | -28 cp | -28 cp | 0 |
| P03 | 1 | FenOnly | e1g1 | d2d3 | -2 cp | -53 cp | 51 |
| P03 | 1 | RandomLocal | h1g1 | d2d3 | -2 cp | -492 cp | 490 |
| P03 | 1 | FenAndLegalMoves | e1g1 | d2d3 | -2 cp | -53 cp | 51 |
| P03 | 2 | FenAndLegalMoves | e1g1 | d2d3 | -2 cp | -53 cp | 51 |
| P03 | 2 | RandomLocal | c4d3 | d2d3 | -2 cp | -145 cp | 143 |
| P03 | 2 | FenOnly | d2d3 | d2d3 | -2 cp | -2 cp | 0 |
| P03 | 3 | FenOnly | d2d3 | d2d3 | -2 cp | -2 cp | 0 |
| P03 | 3 | RandomLocal | c4d3 | d2d3 | -2 cp | -145 cp | 143 |
| P04 | 1 | FenAndLegalMoves | e1g1 | h1h8 | +717 cp | -1 cp | 718 |
| P04 | 1 | RandomLocal | a1a3 | h1h8 | +717 cp | mate -5 | — |
| P04 | 1 | FenOnly | e1g1 | h1h8 | +717 cp | -1 cp | 718 |
| P04 | 2 | FenOnly | e1g1 | h1h8 | +717 cp | -1 cp | 718 |
| P04 | 2 | RandomLocal | a1a8 | h1h8 | +717 cp | +775 cp | 0 |
| P04 | 2 | FenAndLegalMoves | e1g1 | h1h8 | +717 cp | -1 cp | 718 |
| P04 | 3 | FenAndLegalMoves | e1g1 | h1h8 | +717 cp | -1 cp | 718 |
| P04 | 3 | RandomLocal | a1b1 | h1h8 | +717 cp | -855 cp | 1572 |
| P04 | 3 | FenOnly | e1g1 | h1h8 | +717 cp | -1 cp | 718 |
| P05 | 1 | FenOnly | e5d6 | d2d4 | +16 cp | +0 cp | 16 |
| P05 | 1 | RandomLocal | c2c4 | d2d4 | +16 cp | -56 cp | 72 |
| P05 | 1 | FenAndLegalMoves | e5d6 | d2d4 | +16 cp | +0 cp | 16 |
| P05 | 2 | FenAndLegalMoves | e5d6 | d2d4 | +16 cp | +0 cp | 16 |
| P05 | 2 | RandomLocal | d1g4 | d2d4 | +16 cp | -959 cp | 975 |
| P05 | 2 | FenOnly | e5d6 | d2d4 | +16 cp | +0 cp | 16 |
| P05 | 3 | RandomLocal | h2h3 | d2d4 | +16 cp | -22 cp | 38 |
| P05 | 3 | FenAndLegalMoves | e5d6 | d2d4 | +16 cp | +0 cp | 16 |
| P06 | 1 | FenAndLegalMoves | a7a8q | h1g2 | +662 cp | +958 cp | 0 |
| P06 | 1 | RandomLocal | h1g1 | h1g2 | +662 cp | +534 cp | 128 |
| P06 | 1 | FenOnly | a7a8q | h1g2 | +662 cp | +958 cp | 0 |
| P06 | 2 | FenOnly | a7a8q | h1g2 | +662 cp | +958 cp | 0 |
| P06 | 2 | RandomLocal | a7a8n | h1g2 | +662 cp | +0 cp | 662 |
| P06 | 2 | FenAndLegalMoves | a7a8q | h1g2 | +662 cp | +958 cp | 0 |
| P06 | 3 | RandomLocal | a7a8n | h1g2 | +662 cp | +0 cp | 662 |
| P06 | 3 | FenOnly | a7a8q | h1g2 | +662 cp | +958 cp | 0 |
| P07 | 1 | FenOnly | e2e8 | e2e8 | +447 cp | +447 cp | 0 |
| P07 | 1 | RandomLocal | e2e3 | e2e8 | +447 cp | -403 cp | 850 |
| P07 | 1 | FenAndLegalMoves | e2e8 | e2e8 | +447 cp | +447 cp | 0 |
| P07 | 2 | FenAndLegalMoves | e2e8 | e2e8 | +447 cp | +447 cp | 0 |
| P07 | 2 | RandomLocal | e2e5 | e2e8 | +447 cp | -418 cp | 865 |
| P07 | 2 | FenOnly | e2e8 | e2e8 | +447 cp | +447 cp | 0 |
| P07 | 3 | FenOnly | e2e8 | e2e8 | +447 cp | +447 cp | 0 |
| P07 | 3 | RandomLocal | e1d1 | e2e8 | +447 cp | +0 cp | 447 |
| P07 | 3 | FenAndLegalMoves | e2e8 | e2e8 | +447 cp | +447 cp | 0 |
| P08 | 1 | FenAndLegalMoves | d8e7 | d8e7 | -688 cp | -688 cp | 0 |
| P08 | 1 | RandomLocal | d8e7 | d8e7 | -688 cp | -688 cp | 0 |
| P08 | 1 | FenOnly | d8e7 | d8e7 | -688 cp | -688 cp | 0 |
| P08 | 2 | FenOnly | d8e7 | d8e7 | -688 cp | -688 cp | 0 |
| P08 | 2 | RandomLocal | f8e7 | d8e7 | -688 cp | -896 cp | 208 |
| P08 | 2 | FenAndLegalMoves | d8e7 | d8e7 | -688 cp | -688 cp | 0 |
| P08 | 3 | FenAndLegalMoves | d8e7 | d8e7 | -688 cp | -688 cp | 0 |
| P08 | 3 | RandomLocal | f8e7 | d8e7 | -688 cp | -896 cp | 208 |
| P08 | 3 | FenOnly | d8e7 | d8e7 | -688 cp | -688 cp | 0 |
| P09 | 1 | FenOnly | a1a8 | a1a8 | mate +1 | mate +1 | — |
| P09 | 1 | RandomLocal | e1d2 | a1a8 | mate +1 | +441 cp | — |
| P09 | 1 | FenAndLegalMoves | a1a8 | a1a8 | mate +1 | mate +1 | — |
| P09 | 2 | FenAndLegalMoves | a1a8 | a1a8 | mate +1 | mate +1 | — |
| P09 | 2 | RandomLocal | a1b1 | a1a8 | mate +1 | +452 cp | — |
| P09 | 2 | FenOnly | a1a8 | a1a8 | mate +1 | mate +1 | — |
| P09 | 3 | FenOnly | a1a8 | a1a8 | mate +1 | mate +1 | — |
| P09 | 3 | RandomLocal | e1f2 | a1a8 | mate +1 | +389 cp | — |
| P09 | 3 | FenAndLegalMoves | a1a8 | a1a8 | mate +1 | mate +1 | — |
| P10 | 1 | FenAndLegalMoves | g1f3 | c3d5 | +1018 cp | +129 cp | 889 |
| P10 | 1 | RandomLocal | a2a3 | c3d5 | +1018 cp | +111 cp | 907 |
| P10 | 2 | RandomLocal | f2f3 | c3d5 | +1018 cp | +22 cp | 996 |
| P10 | 2 | FenAndLegalMoves | g1f3 | c3d5 | +1018 cp | +129 cp | 889 |
| P10 | 3 | FenAndLegalMoves | g1f3 | c3d5 | +1018 cp | +129 cp | 889 |
| P10 | 3 | RandomLocal | c3b5 | c3d5 | +1018 cp | +31 cp | 987 |
| P10 | 3 | FenOnly | c3d5 | c3d5 | +1018 cp | +1018 cp | 0 |

## Per-Sample Results

| Pos | Label | Prompt | Trial | Final Move | Source | First-Try Legal | Fallback Reason | Raw Output | Latency (ms) |
| --- | --- | --- | ---: | --- | --- | :---: | --- | --- | ---: |
| P01 | opening_after_e4 | `FenOnly` | 1 | `e7e5` | DeepSeek | yes | - | `e7e5` | 732 |
| P01 | opening_after_e4 | `FenAndLegalMoves` | 1 | `e7e5` | DeepSeek | yes | - | `e7e5` | 663 |
| P01 | opening_after_e4 | `FenAndLegalMoves` | 2 | `e7e5` | DeepSeek | yes | - | `e7e5` | 753 |
| P01 | opening_after_e4 | `FenOnly` | 2 | `e7e5` | DeepSeek | yes | - | `e7e5` | 636 |
| P01 | opening_after_e4 | `FenOnly` | 3 | `e7e5` | DeepSeek | yes | - | `e7e5` | 1002 |
| P01 | opening_after_e4 | `FenAndLegalMoves` | 3 | `e7e5` | DeepSeek | yes | - | `e7e5` | 646 |
| P02 | sicilian_early | `FenAndLegalMoves` | 1 | `d7d6` | DeepSeek | yes | - | `d7d6` | 749 |
| P02 | sicilian_early | `FenOnly` | 1 | `d7d6` | DeepSeek | yes | - | `d7d6` | 810 |
| P02 | sicilian_early | `FenOnly` | 2 | `d7d6` | DeepSeek | yes | - | `d7d6` | 814 |
| P02 | sicilian_early | `FenAndLegalMoves` | 2 | `d7d6` | DeepSeek | yes | - | `d7d6` | 612 |
| P02 | sicilian_early | `FenAndLegalMoves` | 3 | `d7d6` | DeepSeek | yes | - | `d7d6` | 779 |
| P02 | sicilian_early | `FenOnly` | 3 | `d7d6` | DeepSeek | yes | - | `d7d6` | 688 |
| P03 | italian_middlegame | `FenOnly` | 1 | `e1g1` | DeepSeek | yes | - | `e1g1` | 618 |
| P03 | italian_middlegame | `FenAndLegalMoves` | 1 | `e1g1` | DeepSeek | yes | - | `e1g1` | 1083 |
| P03 | italian_middlegame | `FenAndLegalMoves` | 2 | `e1g1` | DeepSeek | yes | - | `e1g1` | 725 |
| P03 | italian_middlegame | `FenOnly` | 2 | `d2d3` | DeepSeek | yes | - | `d2d3` | 644 |
| P03 | italian_middlegame | `FenOnly` | 3 | `d2d3` | DeepSeek | yes | - | `d2d3` | 671 |
| P03 | italian_middlegame | `FenAndLegalMoves` | 3 | `d1e2` | Local Fallback | no | service error: error sending request | `-` | 5003 |
| P04 | castling_rights | `FenAndLegalMoves` | 1 | `e1g1` | DeepSeek | yes | - | `e1g1` | 719 |
| P04 | castling_rights | `FenOnly` | 1 | `e1g1` | DeepSeek | yes | - | `e1g1` | 608 |
| P04 | castling_rights | `FenOnly` | 2 | `e1g1` | DeepSeek | yes | - | `e1g1` | 1006 |
| P04 | castling_rights | `FenAndLegalMoves` | 2 | `e1g1` | DeepSeek | yes | - | `e1g1` | 710 |
| P04 | castling_rights | `FenAndLegalMoves` | 3 | `e1g1` | DeepSeek | yes | - | `e1g1` | 660 |
| P04 | castling_rights | `FenOnly` | 3 | `e1g1` | DeepSeek | yes | - | `e1g1` | 593 |
| P05 | en_passant_tactic | `FenOnly` | 1 | `e5d6` | DeepSeek | yes | - | `e5d6` | 691 |
| P05 | en_passant_tactic | `FenAndLegalMoves` | 1 | `e5d6` | DeepSeek | yes | - | `e5d6` | 731 |
| P05 | en_passant_tactic | `FenAndLegalMoves` | 2 | `e5d6` | DeepSeek | yes | - | `e5d6` | 820 |
| P05 | en_passant_tactic | `FenOnly` | 2 | `e5d6` | DeepSeek | yes | - | `e5d6` | 889 |
| P05 | en_passant_tactic | `FenOnly` | 3 | `g2g3` | Local Fallback | no | service error: error sending request | `-` | 5003 |
| P05 | en_passant_tactic | `FenAndLegalMoves` | 3 | `e5d6` | DeepSeek | yes | - | `e5d6` | 634 |
| P06 | promotion_endgame | `FenAndLegalMoves` | 1 | `a7a8q` | DeepSeek | yes | - | `a7a8q` | 760 |
| P06 | promotion_endgame | `FenOnly` | 1 | `a7a8q` | DeepSeek | yes | - | `a7a8q` | 780 |
| P06 | promotion_endgame | `FenOnly` | 2 | `a7a8q` | DeepSeek | yes | - | `a7a8q` | 679 |
| P06 | promotion_endgame | `FenAndLegalMoves` | 2 | `a7a8q` | DeepSeek | yes | - | `a7a8q` | 592 |
| P06 | promotion_endgame | `FenAndLegalMoves` | 3 | `a7a8r` | Local Fallback | no | service error: error sending request | `-` | 5004 |
| P06 | promotion_endgame | `FenOnly` | 3 | `a7a8q` | DeepSeek | yes | - | `a7a8q` | 713 |
| P07 | pinned_rook_defense | `FenOnly` | 1 | `e2e8` | DeepSeek | yes | - | `e2e8` | 587 |
| P07 | pinned_rook_defense | `FenAndLegalMoves` | 1 | `e2e8` | DeepSeek | yes | - | `e2e8` | 539 |
| P07 | pinned_rook_defense | `FenAndLegalMoves` | 2 | `e2e8` | DeepSeek | yes | - | `e2e8` | 851 |
| P07 | pinned_rook_defense | `FenOnly` | 2 | `e2e8` | DeepSeek | yes | - | `e2e8` | 862 |
| P07 | pinned_rook_defense | `FenOnly` | 3 | `e2e8` | DeepSeek | yes | - | `e2e8` | 614 |
| P07 | pinned_rook_defense | `FenAndLegalMoves` | 3 | `e2e8` | DeepSeek | yes | - | `e2e8` | 612 |
| P08 | in_check_evasion | `FenAndLegalMoves` | 1 | `d8e7` | DeepSeek | yes | - | `d8e7` | 723 |
| P08 | in_check_evasion | `FenOnly` | 1 | `d8e7` | DeepSeek | yes | - | `d8e7` | 876 |
| P08 | in_check_evasion | `FenOnly` | 2 | `d8e7` | DeepSeek | yes | - | `d8e7` | 596 |
| P08 | in_check_evasion | `FenAndLegalMoves` | 2 | `d8e7` | DeepSeek | yes | - | `d8e7` | 780 |
| P08 | in_check_evasion | `FenAndLegalMoves` | 3 | `d8e7` | DeepSeek | yes | - | `d8e7` | 977 |
| P08 | in_check_evasion | `FenOnly` | 3 | `d8e7` | DeepSeek | yes | - | `d8e7` | 663 |
| P09 | mate_in_one | `FenOnly` | 1 | `a1a8` | DeepSeek | yes | - | `a1a8` | 633 |
| P09 | mate_in_one | `FenAndLegalMoves` | 1 | `a1a8` | DeepSeek | yes | - | `a1a8` | 935 |
| P09 | mate_in_one | `FenAndLegalMoves` | 2 | `a1a8` | DeepSeek | yes | - | `a1a8` | 653 |
| P09 | mate_in_one | `FenOnly` | 2 | `a1a8` | DeepSeek | yes | - | `a1a8` | 649 |
| P09 | mate_in_one | `FenOnly` | 3 | `a1a8` | DeepSeek | yes | - | `a1a8` | 640 |
| P09 | mate_in_one | `FenAndLegalMoves` | 3 | `a1a8` | DeepSeek | yes | - | `a1a8` | 691 |
| P10 | hanging_queen_tactic | `FenAndLegalMoves` | 1 | `g1f3` | DeepSeek | yes | - | `g1f3` | 637 |
| P10 | hanging_queen_tactic | `FenOnly` | 1 | `g1e2` | Local Fallback | no | illegal candidate: b1c3 | `b1c3` | 577 |
| P10 | hanging_queen_tactic | `FenOnly` | 2 | `h2h3` | Local Fallback | no | illegal candidate: b1c3 | `b1c3` | 1061 |
| P10 | hanging_queen_tactic | `FenAndLegalMoves` | 2 | `g1f3` | DeepSeek | yes | - | `g1f3` | 709 |
| P10 | hanging_queen_tactic | `FenAndLegalMoves` | 3 | `g1f3` | DeepSeek | yes | - | `g1f3` | 646 |
| P10 | hanging_queen_tactic | `FenOnly` | 3 | `c3d5` | DeepSeek | yes | - | `c3d5` | 592 |
