# City points: results

Counts are correct / n. Primary result: holdout.

| tool | set | n | country | city correct | city wrong | city none |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| thereabouts | split holdout | 80 | 80 (100.0%) | 78 (97.5%) | 2 | 0 |
| thereabouts | split dev | 40 | 40 (100.0%) | 37 (92.5%) | 3 | 0 |
| thereabouts | split all | 120 | 120 (100.0%) | 115 (95.8%) | 5 | 0 |
| thereabouts | group large-city | 60 | 60 (100.0%) | 57 (95.0%) | 3 | 0 |
| thereabouts | group neighbour | 24 | 24 (100.0%) | 24 (100.0%) | 0 | 0 |
| thereabouts | group town | 18 | 18 (100.0%) | 18 (100.0%) | 0 | 0 |
| thereabouts | group rural | 18 | 18 (100.0%) | 16 (88.9%) | 2 | 0 |
| reverse_geocoder | split holdout | 80 | 78 (97.5%) | 31 (38.8%) | 49 | 0 |
| reverse_geocoder | split dev | 40 | 40 (100.0%) | 20 (50.0%) | 20 | 0 |
| reverse_geocoder | split all | 120 | 118 (98.3%) | 51 (42.5%) | 69 | 0 |
| reverse_geocoder | group large-city | 60 | 60 (100.0%) | 12 (20.0%) | 48 | 0 |
| reverse_geocoder | group neighbour | 24 | 24 (100.0%) | 20 (83.3%) | 4 | 0 |
| reverse_geocoder | group town | 18 | 18 (100.0%) | 17 (94.4%) | 1 | 0 |
| reverse_geocoder | group rural | 18 | 16 (88.9%) | 2 (11.1%) | 16 | 0 |

| tool | version | median ms | p99 ms |
| --- | --- | ---: | ---: |
| thereabouts | 0.3.3 | 0.0191 | 0.0359 |
| reverse_geocoder | 1.5.1 | 0.0295 | 0.0503 |
