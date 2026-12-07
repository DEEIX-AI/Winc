extends Node2D

@export var title = &"Player"
var sprite = $World/Sprite
var camera = %Camera
var speed: float = 2.0
const Icon = preload("res://icon.svg")

func _ready() -> void:
	var path: NodePath = ^"World/Sprite"
	var positions: Array[Vector2] = [Vector2.ZERO]
	for index: int in range(len(positions)):
		print(positions[index], path)
	print("""First line
Second line""")
