# comment
CC := gcc
SRC = $(wildcard *.c)
OBJ = $(SRC:.c=.o)
all: $(OBJ)
	$(CC) -o $@ $^ "$(CFLAGS)"
	@echo $$HOME
MAKEFILE_SYNTAX_TEST_VAR := true
export FLAGS += false 42 "include"
ARGS := first \
  if echo $(CC)
build check: all
	-@if true; then echo "$(CC)"; fi # shell text
ifeq ($(OS),Linux)
include $(LOCAL_PATH)/config.mk
endif
