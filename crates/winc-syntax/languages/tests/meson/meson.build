# Meson build file
project('demo', 'vala', 'c',
  version : '0.1.0',
  default_options : ['warning_level=2'],
)

deps = [
  dependency('glib-2.0'),
  dependency('gobject-2.0'),
]

exe = executable('demo',
  files('main.vala'),
  dependencies : deps,
  install : true,
)

if get_option('tests')
  test('unit', exe)
endif
