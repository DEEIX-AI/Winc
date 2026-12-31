// Find movies featuring a person.
MATCH (person:Person {name: $name})-[:ACTED_IN]->(movie:Movie)
/* Keep only releases from this century,
   and at least one review. */
WHERE movie.released >= 2000 AND movie.reviewCount > 0
RETURN person.name AS actor, movie.title AS title, movie.released
ORDER BY movie.released DESC
LIMIT 10;

CREATE (p:Person {name: 'Ada', `nick name`: "Countess"})-[:KNOWS {since: 1842}]->(q:Person)
SET p.score = 1.5e2, q.active = true, q.tags = ['math', "engine"]
merge (p)-[:WORKS_WITH]->(q)
with p, count(*) AS total where total > 3
UNWIND [1, 2, 3] AS n
CALL db.labels() YIELD label
RETURN label, toUpper($name), p.name;
match (other:Person) where other.name = 'Ada' return other
