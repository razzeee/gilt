#define _GNU_SOURCE
#include <fcntl.h>
#include <limits.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/wait.h>
#include <unistd.h>

static void fail(const char *operation) {
    fprintf(stderr, "gilt: %s\n", operation);
    exit(2);
}

static int copy(int input, int output) {
    char buffer[16384];
    ssize_t n;
    while ((n = read(input, buffer, sizeof buffer)) > 0) {
        if (write(output, buffer, n) != n) return -1;
    }
    return n;
}

static int run(const char *root, char **args, int output, unsigned seconds) {
    char path[PATH_MAX];
    if (snprintf(path, sizeof path, "%s/%s", root, args[0]) >= (int)sizeof path)
        fail("tool path too long");
    if (ftruncate(output, 0) || lseek(output, 0, SEEK_SET) < 0)
        fail("cannot reset output");
    pid_t pid = fork();
    if (pid < 0) fail("cannot start process");
    if (!pid) {
        if (dup2(output, STDOUT_FILENO) < 0) _exit(126);
        alarm(seconds);
        execv(path, args);
        perror(path);
        _exit(126);
    }
    int status;
    if (waitpid(pid, &status, 0) < 0) fail("cannot wait for process");
    if (!WIFEXITED(status)) return 128 + WTERMSIG(status);
    return WEXITSTATUS(status);
}

int main(int argc, char **argv) {
    char root[PATH_MAX];
    ssize_t length = readlink("/proc/self/exe", root, sizeof root);
    if (length <= 0 || length == (ssize_t)sizeof root) fail("cannot locate installation");
    root[length] = 0;
    *strrchr(root, '/') = 0;
    for (int fd = STDIN_FILENO; fd <= STDERR_FILENO; fd++) {
        if (fcntl(fd, F_GETFD) < 0 && open("/dev/null", O_RDWR) != fd)
            fail("cannot initialize standard streams");
    }
    int files[6];
    char paths[6][32];
    for (int i = 0; i < 6; i++) {
        files[i] = memfd_create("gilt", 0);
        if (files[i] < 0) fail("cannot allocate buffer");
        snprintf(paths[i], sizeof paths[i], "/proc/self/fd/%d", files[i]);
    }
    char *source = argc > 2 ? argv[2] : "";
    const char *limits[] = {"GILT_TOKEN_BYTES", "GILT_ARITHMETIC_WORDS"};
    for (int i = 0; i < 2; i++) {
        const char *value = getenv(limits[i]);
        if (!value) value = "";
        if (dprintf(files[5], "%s\n", strchr(value, '\n') ? "!" : value) < 0)
            fail("cannot store environment");
    }
    if (dprintf(files[5], "%s\n", source) < 0) fail("cannot store argument");
    char count[16], status[16] = "0", state[32] = "start";
    snprintf(count, sizeof count, "%d", argc);
    char *driver[] = {"driver", state, status, count, argc > 1 ? argv[1] : "",
                      paths[5], paths[0], paths[4], NULL};
    int request = memfd_create("request", MFD_CLOEXEC);
    if (request < 0) fail("cannot allocate request");
    for (;;) {
        if (run(root, driver, request, 0) || lseek(request, 0, SEEK_SET) < 0)
            fail("driver failed");
        char line[256];
        size_t n = 0;
        do {
            if (n == sizeof line || read(request, line + n, 1) != 1)
                fail("invalid driver request");
        } while (line[n++] != '\n');
        line[n-1] = 0;
        int code;
        if (sscanf(line, "exit %d", &code) == 1) {
            if (copy(request, code ? STDERR_FILENO : STDOUT_FILENO)) fail("write failed");
            return code;
        }
        if (sscanf(line, "copy %31s", state) == 1) {
            int fd = open(source, O_RDONLY);
            code = fd < 0 || copy(fd, files[0]) ? 2 : 0;
            if (fd >= 0) close(fd);
        } else {
            int slot, offset;
            unsigned seconds;
            if (sscanf(line, "run %31s %d %u %n", state, &slot, &seconds, &offset) != 3 ||
                slot < 1 || slot > 4) fail("invalid process request");
            char *args[16] = {0};
            int i = 0;
            for (char *s = strtok(line + offset, " "); s; s = strtok(NULL, " ")) {
                if (i == 15) fail("too many tool arguments");
                if (*s == '$' && s[1] >= '0' && s[1] <= '4' && !s[2])
                    s = paths[s[1]-'0'];
                args[i++] = s;
            }
            if (!i) fail("missing tool name");
            code = run(root, args, files[slot], seconds);
        }
        snprintf(status, sizeof status, "%d", code);
    }
}
