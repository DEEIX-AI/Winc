# Crystal syntax sample
require "json"

module Demo
  VERSION = "1.0.0"

  @[JSON::Field(key: "total")]
  class Counter(T)
    @@instances = 0
    getter total : Int32

    def initialize(@total : Int32 = 0)
      @@instances += 1
    end

    def add!(amount : Int32) : Int32
      @total += amount
    end

    def empty? : Bool
      @total.zero?
    end
  end
end

counter = Demo::Counter(Int32).new
numbers = [0x1F_u8, 0b1010, 1_000, 1.5e2_f64]
puts "total: #{counter.add!(2)}"

text = <<-SQL
  SELECT * FROM users WHERE id = #{counter.total}
SQL

regex = /user\/\d+/i
chars = /[a-z\/]+/
words = %w[one two three]
raw = %q(no #{interpolation})
char = 'a'
symbol = :name
macro_name = {{ @type }}

if counter.total > 0
  puts "positive"
elsif counter.empty?
  puts "empty"
else
  puts `date`
end
