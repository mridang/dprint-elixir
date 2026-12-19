#pragma once
#include <stddef.h>
#include <stdarg.h>
typedef struct FILE FILE;
extern FILE *stderr;
extern FILE *stdout;
int fprintf(FILE *, const char *, ...);
int fputs(const char *, FILE *);
int fputc(int, FILE *);
int fclose(FILE *);
int fflush(FILE *);
int snprintf(char *, size_t, const char *, ...);
int vsnprintf(char *, size_t, const char *, va_list);
int fdopen_dummy(void);
FILE *fdopen(int, const char *);
int fwrite_dummy(void);
size_t fwrite(const void *, size_t, size_t, FILE *);
int printf(const char *, ...);
int putchar(int);
