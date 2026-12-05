def report [input: path, limit: int] {
  let rows = open $input | where size > 10 | sort-by name | first $limit
  print $"Rows: ($rows | length)"
  let pattern = r#'\.csv$'#
  $rows | select name size
  $rows | get size | each { |size| $size | into int } | uniq --count
}
