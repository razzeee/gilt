#define _GNU_SOURCE
#include <fcntl.h>
#include <limits.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/stat.h>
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

static int compare(int a, int b) {
    char left[16384], right[16384];
    for (off_t pos = 0;;) {
        ssize_t n = pread(a, left, sizeof left, pos);
        ssize_t m = pread(b, right, sizeof right, pos);
        if (n < 0 || m < 0) return 2;
        if (n != m || memcmp(left, right, n)) return 1;
        if (!n) return 0;
        pos += n;
    }
}

static int replace(const char *source, int original, int formatted) {
    char path[PATH_MAX];
    const char *slash = strrchr(source, '/');
    int prefix = slash ? slash + 1 - source : 0;
    if (snprintf(path, sizeof path, "%.*s.gilt.XXXXXX", prefix, source) >= (int)sizeof path)
        return 2;
    int out = mkstemp(path);
    if (out < 0) return 2;
    int failed = lseek(formatted, 0, SEEK_SET) < 0 || copy(formatted, out);
    struct stat st;
    int current = open(source, O_RDWR | O_NOFOLLOW | O_NONBLOCK);
    failed = failed || current < 0 || fstat(current, &st) || !S_ISREG(st.st_mode) ||
             fchmod(out, st.st_mode & 0777) || fsync(out);
    if (close(out)) failed = 1;
    struct stat target;
    int changed = !failed && (compare(original, current) || lstat(source, &target) ||
                              st.st_dev != target.st_dev || st.st_ino != target.st_ino);
    if (current >= 0) close(current);
    if (failed || changed || rename(path, source)) {
        unlink(path);
        return changed ? 1 : 2;
    }
    return 0;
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
    char count[16], status[16] = "0", state[32] = "start", bytes[32] = "0";
    snprintf(count, sizeof count, "%d", argc);
    char *driver[] = {"driver", state, status, count, argc > 1 ? argv[1] : "",
                      paths[5], paths[0], paths[4], argc > 3 ? argv[3] : "", paths[1], bytes, NULL};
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
        int report = sscanf(line, "report %d", &code) == 1;
        if (report || sscanf(line, "exit %d", &code) == 1) {
            if (copy(request, code && !report ? STDERR_FILENO : STDOUT_FILENO)) fail("write failed");
            return code;
        }
        int regular = sscanf(line, "regular %31s", state) == 1;
        if (regular || sscanf(line, "copy %31s", state) == 1) {
            int fd = open(source, O_RDONLY | (regular ? O_NOFOLLOW | O_NONBLOCK : 0));
            struct stat st;
            code = fd < 0 || (regular && (fstat(fd, &st) || !S_ISREG(st.st_mode))) ||
                   copy(fd, files[0]) ? 2 : 0;
            if (fd >= 0) close(fd);
            if (!code && regular) {
                if (fstat(files[0], &st)) code = 2;
                else snprintf(bytes, sizeof bytes, "%lld", (long long)st.st_size);
            }
        } else if (sscanf(line, "compare %31s", state) == 1) {
            code = compare(files[0], files[3]);
        } else if (sscanf(line, "replace %31s", state) == 1) {
            code = replace(source, files[0], files[3]);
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
