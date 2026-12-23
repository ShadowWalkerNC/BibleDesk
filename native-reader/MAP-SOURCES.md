# Prayer Atlas offline map provenance (private candidate)

Natural Earth Admin 0 Countries 1:110m scale, v5.1.2, exact Git blob 1e6ab74c7042f97013be69ceec798be8e1aff27d.
Dataset: https://github.com/nvkelso/natural-earth-vector/blob/v5.1.2/geojson/ne_110m_admin_0_countries.geojson
License: https://www.naturalearthdata.com/about/terms-of-use/ (public domain).
Dataset explanation: https://www.naturalearthdata.com/downloads/110m-cultural-vectors/

Derived files:
* atlas-countries.tsv: 177 features, ADM0_A3, NAME_LONG, CONTINENT, SUBREGION, LABEL_X/Y rounded to 0.01 degrees, aliases from ADMIN/NAME/NAME_EN/FORMAL_EN plus explicit USA/US/UK/United Kingdom.
* atlas-outlines.txt: outer polygon rings only, Douglas-Peucker simplification in degrees at tolerance 0.9 and rounded to 0.1 degrees; rings reduced below four points omitted. 217 coarse outlines including country boundaries. Renderer skips segments spanning >180 degrees, to avoid lines across map.
* Natural Earth depicts de facto boundaries; this simplified map is not authoritative and is for aggregate orientation only. Small countries not represented by this scale may be unplaced.
* No personal locations, prayer text, geocoding, API credentials, analytics, networking or persisted schema changes. Exact matching only; ambiguous country aliases and unmatched or region-only labels are not pinned. A region filter still includes matching country continents/subregions and exact broad labels. Map uses source cartographic label points, not a prayer's position. Status, category and search filters apply to both map and list.

Integration: copy only prayer.rs, prayer_map.rs, atlas-countries.tsv and atlas-outlines.txt to native-reader/desktop/src after confirming exact current prayer.rs remains original; preserve existing other work. No dependency changes. Desktop harness still requires actual integrated compile/GUI test. Do not distribute private fixture/profile material.
