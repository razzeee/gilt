#define _GNU_SOURCE
#include <ctype.h>
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <ftw.h>
#include <limits.h>
#include <poll.h>
#include <spawn.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/file.h>
#include <sys/mman.h>
#include <sys/pidfd.h>
#include <sys/signalfd.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

static void fail(const char *operation) {
    fprintf(stderr, "gilt: %s\n", operation);
    exit(2);
}

static int copy_limit(int input, int output, size_t remaining) {
    char buffer[16384];
    ssize_t n;
    while ((n = read(input, buffer, remaining < sizeof buffer ? remaining : sizeof buffer)) > 0) {
        if (write(output, buffer, n) != n) return -1;
        remaining -= n;
    }
    return n;
}

static int copy(int input, int output) {
    return copy_limit(input, output, (size_t)-1);
}

static int create_tree(const char *root, int request, int detail) {
    char path[PATH_MAX];
    if (!*root || snprintf(path, sizeof path, "%s", root) >= (int)sizeof path) return 3;
    for (char *p = path + 1;; p++) {
        if (*p && *p != '/') continue;
        char end = *p;
        *p = 0;
        if (mkdir(path, 0777) && errno != EEXIST) return 3;
        if (!end) break;
        *p = end;
    }
    if (chdir(path)) return 3;
    FILE *stream = fdopen(dup(request), "r");
    if (!stream) return 3;
    off_t begin = ftello(stream);
    char *data = NULL;
    size_t size = 0;
    int status = 0;
    for (int publish = 0; publish < 2 && !status; publish++) {
        if (fseeko(stream, begin, SEEK_SET)) fail("cannot read file list");
        while (fgets(path, sizeof path, stream)) {
            path[strcspn(path, "\n")] = 0;
            struct stat st;
            if (*path == '/') {
                if (publish) {
                    if (mkdir(path+1, 0777) && errno != EEXIST) status = 3;
                } else if (!lstat(path+1, &st)) {
                    DIR *dir = S_ISDIR(st.st_mode) ? opendir(path+1) : NULL;
                    if (!dir) status = 2;
                    else {
                        struct dirent *entry;
                        errno = 0;
                        while ((entry = readdir(dir))) {
                            if (strcmp(entry->d_name, ".") && strcmp(entry->d_name, "..")) {
                                status = 2;
                                break;
                            }
                        }
                        if (errno) status = 3;
                        closedir(dir);
                    }
                } else if (errno != ENOENT) status = 3;
            } else {
                ssize_t n = getdelim(&data, &size, 0, stream);
                if (n <= 0 || data[n-1]) fail("invalid file list");
                if (publish) {
                    int fd = open(path, O_CREAT | O_EXCL | O_WRONLY, 0666);
                    if (fd < 0) status = 3;
                    else {
                        if (write(fd, data, n-1) != n-1) status = 3;
                        if (close(fd)) status = 3;
                    }
                } else if (!lstat(path, &st)) status = 1;
                else if (errno != ENOENT) status = 3;
            }
            if (status) {
                if (dprintf(detail, "%s\n", path + (*path == '/')) < 0) fail("cannot store path");
                break;
            }
        }
        if (ferror(stream)) status = 3;
    }
    free(data);
    fclose(stream);
    return status;
}

static int load_limit(const char *path, int output, size_t limit) {
    int fd = open(path, O_RDONLY | O_NONBLOCK | O_NOFOLLOW);
    if (fd < 0) return 3;
    struct stat st;
    int failed = fstat(fd, &st) || !S_ISREG(st.st_mode) ||
                 ftruncate(output, 0) || lseek(output, 0, SEEK_SET) < 0 ||
                 copy_limit(fd, output, limit);
    close(fd);
    return failed ? 3 : 0;
}

static int load(const char *path, int output) {
    return load_limit(path, output, (size_t)-1);
}

static int resolve_paths(const char *base, int request, int output, int read_file) {
    const char *slash = strrchr(base, '/');
    size_t prefix = slash ? (size_t)(slash + 1 - base) : 0;
    FILE *input = fdopen(dup(request), "r");
    if (!input || ftruncate(output, 0) || lseek(output, 0, SEEK_SET) < 0)
        fail("cannot resolve paths");
    char name[PATH_MAX], path[PATH_MAX], resolved[PATH_MAX];
    int code = 0;
    while (fgets(name, sizeof name, input)) {
        size_t n = strcspn(name, "\n");
        if (!n || !name[n]) { code = 2; break; }
        name[n] = 0;
        if (snprintf(path, sizeof path, "%.*s%s", name[0] == '/' ? 0 : (int)prefix,
                     base, name) >= (int)sizeof path || !realpath(path, resolved) ||
            strchr(resolved, '\n')) {
            code = 2;
            break;
        }
        if (read_file) {
            code = load(resolved, output);
            break;
        }
        if (dprintf(output, "%s\n", resolved) < 0) fail("cannot store path");
    }
    if (ferror(input)) code = 2;
    fclose(input);
    return code;
}

static int ancestors(const char *path, const char *manifest, const char *boundary,
                     char *selection, char *parent, int output) {
    struct stat st;
    if (lstat(path, &st) || !realpath(path, selection)) return 3;
    if (S_ISLNK(st.st_mode) || strchr(selection, '\n')) return 2;
    strcpy(parent, selection);
    if (S_ISREG(st.st_mode)) {
        char *slash = strrchr(parent, '/');
        slash[slash == parent] = 0;
    } else if (!S_ISDIR(st.st_mode)) return 2;
    char dir[PATH_MAX], entry[PATH_MAX];
    strcpy(dir, parent);
    for (;;) {
        if (snprintf(entry, sizeof entry, "%s/%s", dir, manifest) >= (int)sizeof entry) return 3;
        if (!stat(entry, &st)) {
            if (S_ISREG(st.st_mode)) return dprintf(output, "M%s\n", dir) < 0 ? 3 : 0;
        } else if (errno != ENOENT) return 3;
        if (snprintf(entry, sizeof entry, "%s/%s", dir, boundary) >= (int)sizeof entry) return 3;
        if (!stat(entry, &st)) {
            return dprintf(output, "G%s\n", dir) < 0 ? 3 : 0;
        } else if (errno != ENOENT) return 3;
        if (!strcmp(dir, "/")) return 0;
        char *slash = strrchr(dir, '/');
        slash[slash == dir] = 0;
    }
}

static char **entries;
static size_t used, capacity;

static int visit(const char *path, const struct stat *st, int type, struct FTW *info) {
    if (info->level && path[info->base] == '.')
        return type == FTW_D ? FTW_SKIP_SUBTREE : FTW_CONTINUE;
    if (type == FTW_SL || strchr(path, '\n')) return FTW_STOP;
    if (type == FTW_DNR || type == FTW_NS) return -1;
    if (type == FTW_F && S_ISREG(st->st_mode)) {
        if (used == capacity) {
            capacity = capacity ? capacity * 2 : 32;
            entries = reallocarray(entries, capacity, sizeof *entries);
            if (!entries) fail("cannot allocate path list");
        }
        entries[used] = strdup(path);
        if (!entries[used]) fail("cannot store path");
        used++;
    }
    return FTW_CONTINUE;
}

static int order(const void *a, const void *b) {
    return strcmp(*(const char *const *)a, *(const char *const *)b);
}

static int collect(const char *dir, const char *input, int output) {
    FILE *stream = fopen(input, "r");
    if (!stream) return 3;
    char line[PATH_MAX], path[PATH_MAX], full[PATH_MAX];
    int code = 0;
    while (fgets(line, sizeof line, stream)) {
        if (!strchr(line, '\n')) { code = 2; break; }
        line[strcspn(line, "\n")] = 0;
        struct stat st;
        size_t prefix = strlen(dir);
        if (snprintf(path, sizeof path, "%s/%s", dir, line) >= (int)sizeof path ||
            lstat(path, &st) || S_ISLNK(st.st_mode) || !realpath(path, full) ||
            strncmp(dir, full, prefix) || (prefix > 1 && full[prefix] && full[prefix] != '/')) {
            code = 2;
            break;
        }
        int rc = nftw(full, visit, 16, FTW_PHYS | FTW_ACTIONRETVAL);
        if (rc) { code = rc == FTW_STOP ? 2 : 3; break; }
    }
    if (ferror(stream)) code = 3;
    fclose(stream);
    if (used) qsort(entries, used, sizeof *entries, order);
    for (size_t i = 0; i < used; i++) {
        if ((!i || strcmp(entries[i-1], entries[i])) && dprintf(output, "%s\n", entries[i]) < 0)
            code = 3;
    }
    for (size_t i = 0; i < used; i++) free(entries[i]);
    free(entries);
    entries = NULL;
    capacity = used = 0;
    return code;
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

static int unchanged(const char *path, int snapshot) {
    struct stat st;
    if (fstat(snapshot, &st)) return 0;
    int fd = open(path, O_RDONLY | O_NONBLOCK | O_NOFOLLOW);
    if (fd < 0) return errno == ENOENT && !st.st_size;
    int same = st.st_size && !compare(fd, snapshot);
    close(fd);
    return same;
}

static int protected_path(const char *dir, const char *path, const char *inputs) {
    FILE *stream = fopen(inputs, "r");
    if (!stream) return 1;
    char name[PATH_MAX], full[PATH_MAX], resolved[PATH_MAX];
    struct stat target, source;
    int exists = !lstat(path, &target);
    int unsafe = exists && (!S_ISREG(target.st_mode) || target.st_nlink != 1);
    while (!unsafe && fgets(name, sizeof name, stream)) {
        if (!strchr(name, '\n')) { unsafe = 1; break; }
        name[strcspn(name, "\n")] = 0;
        if (snprintf(full, sizeof full, "%s/%s", dir, name) >= (int)sizeof full) {
            unsafe = 1;
            break;
        }
        if (exists && !stat(full, &source) && target.st_dev == source.st_dev &&
            target.st_ino == source.st_ino) unsafe = 1;
        char *base = strrchr(full, '/');
        *base++ = 0;
        if (!strcmp(base, strrchr(path, '/')+1) && realpath(full, resolved) &&
            strlen(resolved) == (size_t)(strrchr(path, '/')-path) &&
            !strncmp(resolved, path, strlen(resolved))) unsafe = 1;
    }
    if (ferror(stream)) unsafe = 1;
    fclose(stream);
    return unsafe;
}

static int snapshot(const char *dir, const char *folder, const char *name, const char *inputs,
                    int original, int replacement, const char *manifest, int prior) {
    char cache[PATH_MAX], path[PATH_MAX], source[PATH_MAX], temp[PATH_MAX];
    if (snprintf(cache, sizeof cache, "%s/%s", dir, folder) >= (int)sizeof cache ||
        snprintf(path, sizeof path, "%s/%s", cache, name) >= (int)sizeof path ||
        snprintf(source, sizeof source, "%s/%s", dir, manifest) >= (int)sizeof source ||
        snprintf(temp, sizeof temp, "%s/.tmp.XXXXXX", cache) >= (int)sizeof temp) return 3;
    if (replacement < 0) {
        struct stat st;
        if (lstat(cache, &st)) return errno == ENOENT ? 1 : 3;
        if (!S_ISDIR(st.st_mode) || protected_path(dir, path, inputs)) return 2;
        if (lstat(path, &st)) return errno == ENOENT ? 1 : 3;
        return load(path, original);
    }
    if (mkdir(cache, 0700) && errno != EEXIST) return 3;
    int lock = open(cache, O_NOFOLLOW | O_DIRECTORY | O_RDONLY);
    if (lock < 0) return 3;
    int code = 3;
    if (!flock(lock, LOCK_EX | LOCK_NB) && unchanged(source, prior) &&
        !protected_path(dir, path, inputs) && unchanged(path, original)) {
        int fd = mkstemp(temp);
        if (fd >= 0) {
            int failed = lseek(replacement, 0, SEEK_SET) < 0 || copy(replacement, fd) || fsync(fd);
            if (close(fd) || failed || rename(temp, path)) unlink(temp);
            else code = 0;
        }
    }
    close(lock);
    return code;
}

static int write_file(const char *source, int original, int formatted) {
    char path[PATH_MAX];
    const char *slash = strrchr(source, '/');
    int prefix = slash ? slash + 1 - source : 0;
    if (snprintf(path, sizeof path, "%.*s.gilt.XXXXXX", prefix, source) >= (int)sizeof path)
        return 2;
    int out = mkstemp(path);
    if (out < 0) return 2;
    int failed = lseek(formatted, 0, SEEK_SET) < 0 || copy(formatted, out);
    if (original < 0) {
        if (close(out) || failed || renameat2(AT_FDCWD, path, AT_FDCWD, source, RENAME_NOREPLACE)) {
            unlink(path);
            return 2;
        }
        return 0;
    }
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

static int publish(const char *dest, int *files, char **names, int count) {
    char tmp[PATH_MAX];
    const char *slash = strrchr(dest, '/');
    int prefix = slash ? (int)(slash - dest + 1) : 0;
    if (snprintf(tmp, sizeof tmp, "%.*s.gilt.XXXXXX", prefix, dest) >= (int)sizeof tmp)
        return 1;
    sigset_t mask, old;
    sigfillset(&mask);
    if (sigprocmask(SIG_BLOCK, &mask, &old)) return 1;
    int rc = 1;
    int committing = 0;
    if (mkdtemp(tmp)) {
        int dir = open(tmp, O_DIRECTORY | O_RDONLY);
        if (dir >= 0) {
            int i = 0;
            for (; i < count; i++) {
                int fd = openat(dir, names[i], O_CREAT | O_EXCL | O_WRONLY, i ? 0600 : 0700);
                if (fd < 0) break;
                int failed = lseek(files[i], 0, SEEK_SET) < 0 || copy(files[i], fd);
                if (close(fd) || failed) break;
            }
            sigset_t pending;
            committing = i == count && !sigpending(&pending) && !sigismember(&pending, SIGTERM) &&
                         !sigismember(&pending, SIGINT) && !sigismember(&pending, SIGHUP);
            if (committing)
                rc = renameat2(AT_FDCWD, tmp, AT_FDCWD, dest, RENAME_NOREPLACE);
            if (rc) for (i = 0; i < count; i++) unlinkat(dir, names[i], 0);
            close(dir);
        }
        if (rc) rmdir(tmp);
    }
    if (committing) {
        sigaddset(&old, SIGTERM);
        sigaddset(&old, SIGINT);
        sigaddset(&old, SIGHUP);
    }
    sigprocmask(SIG_SETMASK, &old, NULL);
    return rc != 0;
}

static int stage_step(const char *root, char *line, int detail, char *program,
                      int interrupts, const sigset_t *original) {
    char *op = strtok(line, "|");
    char *path = strtok(NULL, "|");
    if (!op || !path) return 1;
    if (!strcmp(op, "chmod")) return chmod(path, 0700) != 0;
    if (!strcmp(op, "run")) {
        char *args[20] = {0}, tool[PATH_MAX];
        int n = 0;
        for (char *s = strtok(NULL, "|"); s; s = strtok(NULL, "|")) {
            if (n == 19) return 1;
            args[n++] = s;
        }
        if (!n) return 1;
        if (args[0][0] == '@') {
            if (snprintf(tool, sizeof tool, "%s/%s", root, args[0]+1) >= (int)sizeof tool) return 1;
            args[0] = tool;
        } else if (!strcmp(args[0], "$")) {
            if (!program) return 1;
            args[0] = program;
        } else if (!strcmp(args[0], "CC")) {
            char *cc = getenv("CC");
            args[0] = cc && *cc ? cc : "gcc";
        }
        pid_t pid = fork();
        if (pid < 0) return 1;
        if (!pid) {
            if (setpgid(0, 0) || sigprocmask(SIG_SETMASK, original, NULL)) _exit(126);
            if (strcmp(path, "-") && !freopen(path, "w", stdout)) _exit(126);
            close_range(3, UINT_MAX, 0);
            if (args[0] == program) execv(program, args);
            else execvp(args[0], args);
            perror(args[0]);
            _exit(127);
        }
        struct pollfd events[] = {{pidfd_open(pid, 0), POLLIN, 0}, {interrupts, POLLIN, 0}};
        int stopped = events[0].fd < 0 || poll(events, 2, -1) < 0 || events[1].revents;
        if (stopped) {
            kill(pid, SIGKILL);
            kill(-pid, SIGKILL);
        }
        if (events[0].fd >= 0) close(events[0].fd);
        int status;
        if (waitpid(pid, &status, 0) != pid || stopped) return 1;
        if (WIFEXITED(status) && !WEXITSTATUS(status)) return 0;
        if (!strcmp(path, "answers")) {
            FILE *answers = fopen(path, "r");
            if (answers) {
                char row[256];
                while (fgets(row, sizeof row, answers)) {
                    if (!strncmp(row, "failed ", 7)) {
                        fclose(answers);
                        return dprintf(detail, "scanner rule enumeration failed: %s", row) < 0 ? 1 : 4;
                    }
                }
                fclose(answers);
            }
        }
        if (dprintf(detail, "%s %s\n", args[0], args[1] ? args[1] : "") < 0) return 1;
        return 4;
    }
    int from = -1, to = -1;
    char *other = strtok(NULL, "|");
    char source[PATH_MAX], dest[PATH_MAX];
    int append = !strcmp(op, "append");
    int equal = !strcmp(op, "equal");
    if (!strcmp(op, "copy")) {
        if (snprintf(source, sizeof source, "%s/%s", root, path) >= (int)sizeof source ||
            snprintf(dest, sizeof dest, "out/%s", path) >= (int)sizeof dest) return 1;
        from = open(source, O_RDONLY);
        to = open(dest, O_CREAT | O_EXCL | O_WRONLY, 0600);
    } else if (append && other) {
        from = open(other, O_RDONLY);
        to = open(path, O_CREAT | O_APPEND | O_WRONLY, 0600);
    } else if (equal && other) {
        if (*path == '@') {
            if (snprintf(source, sizeof source, "%s/%s", root, path+1) >= (int)sizeof source) return 1;
            path = source;
        }
        from = open(path, O_RDONLY);
        to = open(other, O_RDONLY);
    }
    int rc = from < 0 || to < 0 || (equal ? compare(from, to) : copy(from, to)) ||
             (append && write(to, "\n", 1) != 1);
    if (from >= 0) close(from);
    if (to >= 0 && close(to)) rc = 1;
    if (!rc) return 0;
    const char *name = strrchr(path, '/');
    if (dprintf(detail, "%s\n", name ? name+1 : path) < 0) return 1;
    return equal ? 3 : 1;
}

static int remove_entry(const char *path, const struct stat *st, int type, struct FTW *info) {
    (void)st;
    (void)type;
    (void)info;
    return remove(path);
}

static char staging[PATH_MAX];

static void discard_products(void) {
    if (*staging) nftw(staging, remove_entry, 8, FTW_DEPTH | FTW_PHYS);
}

static int prepare_products(const char *dest, char *products) {
    struct stat st;
    if (!lstat(dest, &st) || errno != ENOENT) return 2;
    const char *slash = strrchr(dest, '/');
    int prefix = slash ? (int)(slash - dest + 1) : 0;
    char tmp[PATH_MAX];
    if (snprintf(tmp, sizeof tmp, "%.*s.gilt.XXXXXX", prefix, dest) >= (int)sizeof tmp ||
        atexit(discard_products) || !mkdtemp(tmp)) return 3;
    strcpy(staging, tmp);
    return snprintf(products, PATH_MAX, "%s/products", staging) >= PATH_MAX ? 3 : 0;
}

static int stage(const char *root, const char *dest, int request, int detail, const char *program) {
    char tmp[PATH_MAX];
    const char *slash = strrchr(dest, '/');
    int prefix = slash ? (int)(slash - dest + 1) : 0;
    struct stat st;
    if (!lstat(dest, &st)) return 2;
    if (errno != ENOENT) return 1;
    char resolved[PATH_MAX];
    if (program && (!realpath(program, resolved) || access(resolved, X_OK))) {
        if (dprintf(detail, "%s\n", program) < 0) return 1;
        return 4;
    }
    if (snprintf(tmp, sizeof tmp, "%.*s.gilt.XXXXXX", prefix, dest) >= (int)sizeof tmp) return 1;
    int cwd = open(".", O_DIRECTORY | O_RDONLY);
    if (cwd < 0) return 1;
    sigset_t signals, original;
    sigemptyset(&signals);
    sigaddset(&signals, SIGINT);
    sigaddset(&signals, SIGTERM);
    sigaddset(&signals, SIGHUP);
    if (sigprocmask(SIG_BLOCK, &signals, &original)) { close(cwd); return 1; }
    struct pollfd interrupts = {signalfd(-1, &signals, SFD_CLOEXEC), POLLIN, 0};
    mode_t mask = umask(0077);
    int rc = 1;
    if (interrupts.fd >= 0 && mkdtemp(tmp)) {
        if (!chdir(tmp)) {
            FILE *steps = fdopen(dup(request), "r");
            if (steps && !mkdir("out", 0700)) {
                char line[512];
                while (fgets(line, sizeof line, steps)) {
                    if (poll(&interrupts, 1, 0)) break;
                    if (!strchr(line, '\n')) break;
                    line[strcspn(line, "\n")] = 0;
                    if (!strcmp(line, "publish")) {
                        if (!renameat2(AT_FDCWD, "out", cwd, dest, RENAME_NOREPLACE)) rc = 0;
                        else if (errno == EEXIST) rc = 2;
                        break;
                    }
                    int error = stage_step(root, line, detail, program ? resolved : NULL,
                                           interrupts.fd, &original);
                    if (error) { rc = error; break; }
                }
            }
            if (steps) fclose(steps);
            if (fchdir(cwd)) fail("cannot restore working directory");
        }
        nftw(tmp, remove_entry, 8, FTW_DEPTH | FTW_PHYS);
    }
    umask(mask);
    close(cwd);
    if (interrupts.fd >= 0) close(interrupts.fd);
    sigprocmask(SIG_SETMASK, &original, NULL);
    return rc;
}

enum { artifact_fd = 3 };

static void descriptor_path(char path[32], int fd) {
    snprintf(path, 32, "/proc/self/fd/%d", fd);
}

static int external(char **args, int input, int output, unsigned timeout_ms, int artifact, int produce) {
    int errors = memfd_create("errors", MFD_CLOEXEC);
    posix_spawn_file_actions_t actions;
    if (errors < 0 || lseek(input, 0, SEEK_SET) < 0 ||
        posix_spawn_file_actions_init(&actions) ||
        posix_spawn_file_actions_adddup2(&actions, input, STDIN_FILENO) ||
        posix_spawn_file_actions_adddup2(&actions, output, STDOUT_FILENO) ||
        posix_spawn_file_actions_adddup2(&actions, errors, STDERR_FILENO) ||
        (artifact >= 0 && posix_spawn_file_actions_adddup2(&actions, artifact, artifact_fd)) ||
        posix_spawn_file_actions_addclosefrom_np(&actions, artifact >= 0 ? artifact_fd + 1 : artifact_fd))
        fail("cannot prepare external command");
    pid_t pid;
    int rc = posix_spawnp(&pid, args[0], &actions, NULL, args, environ);
    posix_spawn_file_actions_destroy(&actions);
    if (!rc) {
        struct pollfd child = {.fd = pidfd_open(pid, 0), .events = POLLIN};
        int ready = child.fd < 0 ? -1 : poll(&child, 1, timeout_ms);
        if (ready <= 0) kill(pid, SIGKILL);
        if (child.fd >= 0) close(child.fd);
        int status;
        if (waitpid(pid, &status, 0) < 0) fail("cannot wait for external command");
        if (child.fd < 0) rc = 125;
        else if (!ready || (WIFEXITED(status) && WEXITSTATUS(status) == 124)) rc = 124;
        else if (ready < 0 || !WIFEXITED(status) || WEXITSTATUS(status) ||
                 (produce ? lseek(output, 0, SEEK_END) <= 0 : lseek(errors, 0, SEEK_END) != 0)) rc = 1;
    } else rc = rc == ENOENT ? 127 : 126;
    if (rc && artifact >= 0 && !produce &&
        (lseek(errors, 0, SEEK_SET) < 0 || copy(errors, output)))
        fail("cannot copy compiler diagnostics");
    close(errors);
    return rc;
}

static int valid_macho(int fd, int cpu, int kind) {
    uint32_t header[8];
    struct stat file;
    if (fstat(fd, &file) || !S_ISREG(file.st_mode) ||
        pread(fd, header, sizeof header, 0) != sizeof header ||
        header[0] != 0xfeedfacf || header[1] != (0x1000000u | cpu) ||
        (header[2] & 0x7fffffff) != (cpu == 7 ? 3 : 0) || header[3] != (unsigned)kind ||
        header[5] > file.st_size - 32) return 0;
    off_t pos = 32, end = pos + header[5];
    int text = 0, signature = 0, entry = 0;
    for (unsigned i = 0; i < header[4]; i++) {
        uint32_t cmd[4];
        if (end - pos < 8 || pread(fd, cmd, sizeof cmd, pos) != sizeof cmd ||
            cmd[1] < 8 || cmd[1] % 8 || cmd[1] > end - pos) return 0;
        if (cmd[0] == 0x19) {
            uint64_t range[2];
            if (cmd[1] < 72 || pread(fd, range, sizeof range, pos + 40) != sizeof range ||
                range[0] > (uint64_t)file.st_size || range[1] > (uint64_t)file.st_size - range[0]) return 0;
            if (!memcmp(cmd + 2, "__TEXT\0", 7) && !range[0] && range[1] > (uint64_t)end) text = 1;
        }
        if (cmd[0] == 0x1d) {
            unsigned char magic[4];
            if (cmd[1] != 16 || cmd[2] < end || cmd[3] < 12 || cmd[3] > file.st_size - cmd[2] ||
                pread(fd, magic, 4, cmd[2]) != 4 || memcmp(magic, "\xfa\xde\x0c\xc0", 4)) return 0;
            signature = 1;
        }
        if (cmd[0] == (kind == 2 ? 0x80000028u : 0xdu) && cmd[1] >= 24) entry = 1;
        pos += cmd[1];
    }
    return pos == end && text && entry && signature;
}

static int link_macho(char **args, int input, int output, int request, int cpu, int kind) {
    const char *base = getenv("TMPDIR");
    char tmp[PATH_MAX], stub[PATH_MAX], image[PATH_MAX];
    if (snprintf(tmp, sizeof tmp, "%s/gilt.XXXXXX", base && *base ? base : "/tmp") >= (int)sizeof tmp ||
        !mkdtemp(tmp)) return 1;
    int rc = 1;
    if (snprintf(stub, sizeof stub, "%s/libSystem.tbd", tmp) >= (int)sizeof stub ||
        snprintf(image, sizeof image, "%s/program", tmp) >= (int)sizeof image) goto cleanup;
    int fd = open(stub, O_CREAT | O_EXCL | O_WRONLY, 0600);
    if (fd < 0) goto cleanup;
    int failed = copy(request, fd);
    if (close(fd) || failed) goto cleanup;
    for (int i = 0; args[i]; i++) {
        if (!strcmp(args[i], "@stub")) args[i] = stub;
        if (!strcmp(args[i], "@image")) args[i] = image;
    }
    rc = external(args, input, output, 30000, -1, 0);
    if (rc) goto cleanup;
    fd = open(image, O_RDONLY | O_NOFOLLOW | O_NONBLOCK);
    rc = fd < 0 || !valid_macho(fd, cpu, kind) || ftruncate(output, 0) ||
         lseek(output, 0, SEEK_SET) < 0 || copy(fd, output);
    if (fd >= 0) close(fd);
cleanup:
    nftw(tmp, remove_entry, 8, FTW_DEPTH | FTW_PHYS);
    return rc;
}

static int valid_dll(int fd) {
    uint16_t dos, header[13];
    uint32_t offset;
    off_t size = lseek(fd, 0, SEEK_END);
    if (pread(fd, &dos, 2, 0) != 2 || dos != 0x5a4d ||
        pread(fd, &offset, 4, 60) != 4 || offset < 64 ||
        pread(fd, header, sizeof header, offset) != sizeof header ||
        memcmp(header, "PE\0\0", 4) || header[2] != 0x8664 ||
        header[10] != 240 || !(header[11] & 0x2000) || header[12] != 0x20b) return 0;
    off_t pos = (off_t)offset + 264;
    int text = 0;
    for (unsigned i = 0; i < header[3]; i++, pos += 40) {
        uint32_t section[10];
        if (pread(fd, section, sizeof section, pos) != sizeof section ||
            section[4] > size - section[5]) return 0;
        if (!memcmp(section, ".text\0", 6) && section[4] && (section[9] & 0x20000000)) text = 1;
    }
    return text;
}

static int valid_imports(int fd) {
    off_t size = lseek(fd, 0, SEEK_END), pos = 8;
    char magic[8];
    if (pread(fd, magic, 8, 0) != 8 || memcmp(magic, "!<arch>\n", 8)) return 0;
    int imports = 0;
    while (pos < size) {
        char member[60];
        if (pread(fd, member, 60, pos) != 60 || memcmp(member + 58, "`\n", 2)) return 0;
        off_t bytes = 0;
        int i = 48;
        while (i < 58 && isdigit((unsigned char)member[i])) bytes = bytes * 10 + member[i++] - '0';
        while (i < 58 && member[i] == ' ') i++;
        pos += 60;
        if (!bytes || i != 58 || bytes > size - pos) return 0;
        uint16_t object[4];
        if (bytes >= 20 && pread(fd, object, sizeof object, pos) == sizeof object &&
            !object[0] && object[1] == 0xffff && object[3] == 0x8664) imports++;
        pos += bytes + bytes % 2;
    }
    return pos == size && imports >= 2;
}

static int link_dll(const char *dest, int object, int dll, int library, int log) {
    char products[PATH_MAX], dir[PATH_MAX];
    if (*staging || prepare_products(dest, products) || !realpath(staging, dir)) return 1;
    char path[PATH_MAX + 32], image[PATH_MAX + 32], imports[PATH_MAX + 32];
    snprintf(path, sizeof path, "%s/program.obj", dir);
    snprintf(image, sizeof image, "/out:%s/program.dll", dir);
    snprintf(imports, sizeof imports, "/implib:%s/program.lib", dir);
    if (write_file(path, -1, object)) return 1;
    char *args[] = {"lld-link", "/dll", "/noentry", "/nodefaultlib", "/machine:x64",
                    "/timestamp:0", image, imports, path, NULL};
    int rc = external(args, object, log, 30000, -1, 0);
    if (rc) return rc;
    return load(image + strlen("/out:"), dll) || load(imports + strlen("/implib:"), library) ||
           !valid_dll(dll) || !valid_imports(library);
}

static long long milliseconds(void) {
    struct timespec now;
    if (clock_gettime(CLOCK_MONOTONIC, &now)) fail("cannot read clock");
    return (long long)now.tv_sec * 1000 + now.tv_nsec / 1000000;
}

static int find_tool(const char *tool, const char *path, char candidate[PATH_MAX]) {
    char standard[PATH_MAX];
    int system_path = !path;
    if (system_path) {
        size_t size = confstr(_CS_PATH, standard, sizeof standard);
        if (!size || size > sizeof standard) return 0;
        path = standard;
    }
    for (;;) {
        size_t len = strcspn(path, ":");
        struct stat st;
        if ((!system_path || *path == '/') && len < PATH_MAX &&
            snprintf(candidate, PATH_MAX, "%.*s%s%s", (int)len, path, len ? "/" : "", tool)
                < PATH_MAX &&
            !stat(candidate, &st) && S_ISREG(st.st_mode) && !access(candidate, X_OK)) return 1;
        if (!path[len]) return 0;
        path += len + 1;
    }
}

static int run(const char *root, char **args, int output, unsigned seconds, long long deadline) {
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
        if (!strcmp(args[0], "@sha256sum")) {
            if (chdir(root)) _exit(126);
            if (!find_tool("sha256sum", NULL, path)) _exit(127);
            args[0] = path;
            execv(path, args);
            perror(path);
        } else if (!strcmp(args[0], "sha256sum") || !strcmp(args[0], "node")) {
            execvp(args[0], args);
            perror(args[0]);
        } else {
            execv(path, args);
            perror(path);
        }
        _exit(126);
    }
    if (deadline) {
        struct pollfd child = {.fd = pidfd_open(pid, 0), .events = POLLIN};
        long long remaining = deadline - milliseconds();
        if (child.fd < 0 || remaining <= 0 || poll(&child, 1, remaining) <= 0) kill(pid, SIGKILL);
        if (child.fd >= 0) close(child.fd);
    }
    int status;
    if (waitpid(pid, &status, 0) < 0) fail("cannot wait for process");
    if (!WIFEXITED(status)) return 128 + WTERMSIG(status);
    return WEXITSTATUS(status);
}

static int receive_frame(int output) {
    char header[8193];
    size_t used = 0;
    long length = -1;
    for (;;) {
        if (!fgets(header, sizeof header, stdin)) {
            if (!used && feof(stdin)) return 1;
            fail("incomplete frame header");
        }
        used += strlen(header);
        if (used > 8192 || !strchr(header, '\n')) fail("invalid frame header");
        if (!strcmp(header, "\r\n") || !strcmp(header, "\n")) break;
        if (strncasecmp(header, "Content-Length:", 15)) continue;
        if (length >= 0) fail("duplicate Content-Length");
        char *end;
        length = strtol(header + 15, &end, 10);
        if (end == header + 15 || end[strspn(end, " \t\r\n")] || length < 0 || length > 1048576)
            fail("invalid Content-Length");
    }
    if (length < 0) fail("missing Content-Length");
    if (ftruncate(output, 0) || lseek(output, 0, SEEK_SET) < 0) fail("cannot reset frame");
    while (length) {
        size_t count = length < (long)sizeof header ? (size_t)length : sizeof header;
        if (fread(header, 1, count, stdin) != count) fail("incomplete frame body");
        if (write(output, header, count) != (ssize_t)count) fail("cannot store frame");
        length -= count;
    }
    return 0;
}

static int source_size(int fd, char *bytes, size_t capacity) {
    struct stat st;
    if (fstat(fd, &st)) return 2;
    snprintf(bytes, capacity, "%lld", (long long)st.st_size);
    return 0;
}

static int editor_path(const char *uri, char *path) {
    if (strncasecmp(uri, "file://", 7)) return 0;
    uri += 7;
    if (!strncasecmp(uri, "localhost/", 10)) uri += 9;
    if (*uri != '/') return 0;
    size_t n = 0;
    while (*uri) {
        unsigned char c = *uri++;
        if (c == '%') {
            unsigned x;
            if (!isxdigit((unsigned char)uri[0]) || !isxdigit((unsigned char)uri[1]) ||
                sscanf(uri, "%2x", &x) != 1) return 0;
            c = x;
            uri += 2;
        } else if (c == '?' || c == '#') return 0;
        if (c < 32 || n >= PATH_MAX-1) return 0;
        path[n++] = c;
    }
    path[n] = 0;
    return 1;
}

static int editor_input(const char *path, int documents, int output, int metadata, int selected,
                        int editable) {
    char *line = NULL, *uri = NULL, *text = NULL;
    size_t capacity = 0;
    long long version = 0;
    int result = 2;
    FILE *open_files = fdopen(dup(documents), "r");
    if (!open_files) fail("cannot read open documents");
    rewind(open_files);
    while (getline(&line, &capacity, open_files) >= 0) {
        char *fields = line, file[PATH_MAX];
        char *address = strsep(&fields, "\t");
        if (!fields || !editor_path(address, file) || strcmp(file, path)) continue;
        if (uri) goto done;
        version = strtoll(strsep(&fields, "\t"), NULL, 10);
        uri = strdup(address);
        text = strdup(fields);
        if (!uri || !text) fail("cannot copy open document");
    }
    if (ferror(open_files)) goto done;
    struct stat st;
    int missing = 0;
    if (!lstat(path, &st)) {
        if (!S_ISREG(st.st_mode)) goto done;
        if (st.st_nlink != 1 || !(st.st_mode & 0222) || access(path, W_OK)) editable = 0;
    } else if (errno != ENOENT) goto done;
    else if (!uri) missing = 1;
    if (missing && metadata < 0) { result = 3; goto done; }
    if (output < 0) { result = 0; goto done; }
    off_t start = lseek(output, 0, SEEK_END);
    if (start < 0 || start > 8388608) goto done;
    if (text) {
        size_t n = strcspn(text, "\n") / 2;
        for (size_t i = 0; i < n; i++) text[i] = (text[2*i]-65)*16 + text[2*i+1]-65;
        if (write(output, text, n) != (ssize_t)n) goto done;
    } else if (!missing) {
        int fd = open(path, O_RDONLY | O_NONBLOCK | O_NOFOLLOW);
        if (fd < 0) goto done;
        int error = fstat(fd, &st) || !S_ISREG(st.st_mode) || st.st_size > 1048576 ||
                    copy_limit(fd, output, 1048577);
        close(fd);
        if (error || lseek(output, 0, SEEK_END) - start > 1048576) goto done;
    }
    if (metadata >= 0) {
        if (write(output, "\n", 1) != 1 ||
            dprintf(metadata, "%lld %d %d %lld ", (long long)start, selected,
                    missing ? 2 : editable && uri != NULL, version) < 0) goto done;
        if (uri) {
            if (dprintf(metadata, "%s", uri) < 0) goto done;
        } else {
            if (dprintf(metadata, "file://") < 0) goto done;
            for (const unsigned char *p = (const unsigned char *)path; *p; p++) {
                if (isalnum(*p) || strchr("/-._~", *p)) {
                    if (write(metadata, p, 1) != 1) goto done;
                } else if (dprintf(metadata, "%%%02X", *p) < 0) goto done;
            }
        }
        if (write(metadata, "\n", 1) != 1) goto done;
    }
    result = 0;
done:
    free(uri);
    free(text);
    free(line);
    fclose(open_files);
    return result;
}

static int editor_root(int request, int *files, char *file, char *root) {
    char uri[3*PATH_MAX+16], path[PATH_MAX], parent[PATH_MAX], resolved[PATH_MAX];
    ssize_t n = read(request, uri, sizeof uri-1);
    if (n <= 0 || ftruncate(files[13], 0) || ftruncate(files[14], 0) ||
        lseek(files[14], 0, SEEK_SET) < 0) return 2;
    uri[n] = 0;
    if (!editor_path(uri, file) || strlen(file) < 6 || strcmp(file+strlen(file)-5, ".gilt")) return 2;
    strcpy(parent, file);
    *root = 0;
    for (char *slash; (slash = strrchr(parent, '/')); ) {
        *slash = 0;
        if (!realpath(*parent ? parent : "/", resolved) || (*parent && strcmp(parent, resolved)))
            return 2;
        if (snprintf(path, sizeof path, "%s/modules.json", parent) >= (int)sizeof path) return 2;
        if (!*root) {
            int status = editor_input(path, files[11], files[13], -1, 0, 0);
            if (!status && !*parent) return 2;
            if (!status) strcpy(root, parent);
            else if (status != 3) return 2;
        }
        strcpy(path + strlen(parent), "/gilt.json");
        int project = editor_input(path, files[11], -1, -1, 0, 0);
        if (project != 3) {
            if (project || !*parent || *root || ftruncate(files[13], 0) ||
                ftruncate(files[27], 0) || editor_input(path, files[11], files[13], -1, 0, 0))
                return 2;
            strcpy(root, parent);
            int saved = editor_input(path, files[14], files[27], -1, 0, 0);
            return saved == 3 ? 5 : saved ? 2 : 4;
        }
        strcpy(path + strlen(parent), "/.git");
        if (!access(path, F_OK)) break;
    }
    if (*root) return 0;
    if (ftruncate(files[15], 0) || editor_input(file, files[11], files[15], files[14], 1, 1))
        return 2;
    return 3;
}

static int editor_files(const char *file, const char *root, int *files) {
    FILE *modules = fdopen(dup(files[16]), "r");
    if (!modules) fail("cannot read module list");
    rewind(modules);
    char path[PATH_MAX], name[PATH_MAX], resolved[PATH_MAX], marker[PATH_MAX];
    char **paths = NULL;
    size_t count = 0;
    int found = 0, valid = !ftruncate(files[15], 0);
    while (valid && fgets(name, sizeof name, modules)) {
        size_t n = strcspn(name, "\n");
        if (!name[n] || n < 6 || strcmp(name+n-5, ".gilt\n") || *name == '/') { valid = 0; break; }
        name[n] = 0;
        if (!(count % 64)) {
            paths = reallocarray(paths, count+64, sizeof *paths);
            if (!paths) fail("cannot allocate module paths");
        }
        paths[count] = strdup(name);
        if (!paths[count++]) fail("cannot store module path");
        if (snprintf(path, sizeof path, "%s/%s", root, name) >= (int)sizeof path) { valid = 0; break; }
        char *slash = strrchr(path, '/');
        *slash = 0;
        valid = realpath(path, resolved) && !strcmp(path, resolved);
        while (valid && strcmp(resolved, root)) {
            if (snprintf(marker, sizeof marker, "%s/modules.json", resolved) >= (int)sizeof marker ||
                editor_input(marker, files[11], -1, -1, 0, 0) != 3) { valid = 0; break; }
            strcpy(marker + strlen(resolved), "/gilt.json");
            if (editor_input(marker, files[11], -1, -1, 0, 0) != 3) { valid = 0; break; }
            strcpy(marker + strlen(resolved), "/.git");
            if (!access(marker, F_OK)) { valid = 0; break; }
            *strrchr(resolved, '/') = 0;
        }
        *slash = '/';
        int selected = !strcmp(file, path);
        found += selected;
        if (!valid || editor_input(path, files[11], files[15], files[14], selected, 1)) {
            valid = 0;
            break;
        }
        int c;
        while ((c = fgetc(modules)) != EOF && c != '\n') {}
        if (c == EOF) valid = 0;
    }
    valid = valid && !ferror(modules) && found == 1;
    if (count > 1) qsort(paths, count, sizeof *paths, order);
    for (size_t i = 1; i < count; i++)
        if (!strcmp(paths[i-1], paths[i])) valid = 0;
    for (size_t i = 0; i < count; i++) free(paths[i]);
    free(paths);
    fclose(modules);
    return valid ? 0 : 2;
}

static int executable(const char *tool) {
    char candidate[PATH_MAX];
    return find_tool(tool, strchr(tool, '/') ? "" : getenv("PATH"), candidate);
}

int main(int argc, char **argv) {
    struct timespec started;
    if (clock_gettime(CLOCK_MONOTONIC, &started)) fail("cannot read clock");
    char root[PATH_MAX];
    ssize_t length = readlink("/proc/self/exe", root, sizeof root);
    if (length <= 0 || length == (ssize_t)sizeof root) fail("cannot locate installation");
    root[length] = 0;
    *strrchr(root, '/') = 0;
    for (int fd = STDIN_FILENO; fd <= STDERR_FILENO; fd++) {
        if (fcntl(fd, F_GETFD) < 0 && open("/dev/null", O_RDWR) != fd)
            fail("cannot initialize standard streams");
    }
    struct stat project;
    int versioned = 0;
    for (int i = 1; i < argc; i++) if (!strcmp(argv[i], "--cli-version")) versioned = 1;
    int application = !versioned && argc > 3 && !strcmp(argv[1], "build") && argv[2][0] != '-' &&
        !stat(argv[2], &project) && S_ISDIR(project.st_mode);
    int starter = argc > 3 && !strcmp(argv[1], "init") && !strcmp(argv[3], "--app");
    int package = argc > 1 && !strcmp(argv[1], "package");
    int docs = argc > 1 && !strcmp(argv[1], "docs");
    if (docs || package || application || starter || (argc > 1 && !strcmp(argv[1], "replay"))) {
        char runner[PATH_MAX];
        const char *module = docs ? "docs" : package ? "package" : "application";
        if (snprintf(runner, sizeof runner, "%s/%s.mjs", root, module) >= (int)sizeof runner)
            fail("cannot locate command runner");
        char **args = calloc(argc + 2, sizeof *args);
        if (!args) fail("cannot allocate command arguments");
        args[0] = "node";
        args[1] = runner;
        memcpy(args + 2, argv + 1, (argc - 1) * sizeof *args);
        execvp(args[0], args);
        fail(package || docs ? "cannot launch package runner: install Node.js" : "cannot launch application runner: install Node.js");
    }
    enum { buffers = 35 };
    int files[buffers];
    char paths[buffers][32], input_path[32], artifact_path[32];
    descriptor_path(input_path, STDIN_FILENO);
    descriptor_path(artifact_path, artifact_fd);
    for (int i = 0; i < buffers; i++) {
        files[i] = memfd_create("gilt", 0);
        if (files[i] < 0) fail("cannot allocate buffer");
        descriptor_path(paths[i], files[i]);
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
    char count[16], status[16] = "0", state[32] = "start", bytes[32] = "0", elapsed[32];
    snprintf(count, sizeof count, "%d", argc);
    char **driver = calloc(argc + buffers + 5, sizeof *driver);
    if (!driver) fail("cannot allocate arguments");
    int arguments = memfd_create("arguments", 0);
    if (arguments < 0) fail("cannot allocate arguments");
    char argument_path[32];
    descriptor_path(argument_path, arguments);
    char program[32] = "driver";
    char *fixed[] = {program, state, status, count, argc > 1 ? argv[1] : "",
                     paths[5], paths[0], paths[4], argument_path, paths[1], bytes,
                     paths[7], paths[9], "0", "0", paths[3]};
    memcpy(driver, fixed, sizeof fixed);
    for (int i = 10; i < buffers; i++) driver[i+6] = paths[i];
    for (int i = 2; i < argc; i++) {
        driver[i+buffers+4] = argv[i];
        if (dprintf(files[7], "%s\n", argv[i]) < 0) fail("cannot store arguments");
        const char *part = argv[i], *newline;
        while ((newline = strchr(part, '\n'))) {
            if (dprintf(arguments, "%.*s%c", (int)(newline - part), part, 0) < 0)
                fail("cannot store argument");
            part = newline + 1;
        }
        if (dprintf(arguments, "%s\n", part) < 0) fail("cannot store argument");
    }
    int request = memfd_create("request", MFD_CLOEXEC);
    if (request < 0) fail("cannot allocate request");
    char selection[PATH_MAX], parent[PATH_MAX], dir[PATH_MAX], current[PATH_MAX];
    char products[PATH_MAX] = {0};
    struct reviewed_source {
        struct reviewed_source *next;
        int snapshot;
        char path[];
    } *reviewed = NULL, **tail = &reviewed, *pending = NULL;
    char manifest[32], boundary[32];
    FILE *selected = NULL;
    long long deadline = 0;
    char phase[16];
    struct record {
        struct record *next;
        char key[64];
        size_t size;
        char data[];
    } *records = NULL;
    for (;;) {
        int rc = run(root, driver, request, 0, deadline);
        if (deadline && milliseconds() >= deadline) {
            deadline = 0;
            strcpy(state, "expired");
            strcpy(status, "124");
            continue;
        }
        if (rc || lseek(request, 0, SEEK_SET) < 0)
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
        int index, other, offset, artifact = -1, inspection_path = -1, cpu, kind;
        size_t limit, end;
        char variable[64];
        int regular = sscanf(line, "regular %31s", state) == 1;
        unsigned timeout;
        char name[64];
        int fields = sscanf(line, "phase %31s %15s %u", state, phase, &timeout);
        if (sscanf(line, "dispatch %31s %31s", program, state) == 2) {
            code = 0;
        } else if (sscanf(line, "editorRoot %31s", state) == 1) {
            code = editor_root(request, files, selection, dir);
        } else if (sscanf(line, "editorSource %31s", state) == 1) {
            code = protected_path(dir, selection, paths[28]) ||
                   protected_path(dir, selection, paths[29]) || ftruncate(files[15], 0) ||
                   editor_input(selection, files[11], files[15], files[14], 1, 1);
        } else if (sscanf(line, "editorFiles %31s", state) == 1) {
            code = editor_files(selection, dir, files);
        } else if (sscanf(line, "receive %31s %d", state, &index) == 2) {
            if (index < 0 || index >= buffers) fail("invalid frame buffer");
            code = receive_frame(files[index]);
        } else if (sscanf(line, "send %31s", state) == 1) {
            struct stat st;
            if (fstat(request, &st) || dprintf(STDOUT_FILENO, "Content-Length: %lld\r\n\r\n",
                    (long long)st.st_size - (long long)n) < 0 || copy(request, STDOUT_FILENO))
                fail("cannot send frame");
            code = 0;
        } else if (sscanf(line, "resolve %31s %d %d", state, &index, &other) == 3 ||
                   sscanf(line, "loadPath %31s %d %d", state, &index, &other) == 3) {
            if (index < 0 || index >= argc || other < 0 || other >= buffers)
                fail("invalid path arguments");
            code = resolve_paths(index ? argv[index] : "", request, files[other], line[0] == 'l');
        } else if (sscanf(line, "splice %31s %d %d %zu %zu %d", state, &index, &other,
                          &limit, &end, &offset) == 6) {
            if (index < 0 || index >= buffers || other < 0 || other >= buffers ||
                index == other || offset < 2 || offset >= argc || end < limit)
                fail("invalid splice");
            const char *text = argv[offset];
            text += strspn(text, " \t\r\n");
            size_t len = strlen(text);
            while (len && strchr(" \t\r\n", text[len-1])) len--;
            int in = files[index], out = files[other];
            if (lseek(in, 0, SEEK_SET) < 0 || ftruncate(out, 0) || lseek(out, 0, SEEK_SET) < 0 ||
                copy_limit(in, out, limit) || lseek(in, 0, SEEK_CUR) != (off_t)limit ||
                write(out, text, len) != (ssize_t)len || lseek(in, end, SEEK_SET) < 0 ||
                copy(in, out)) fail("cannot splice input");
            snprintf(bytes, sizeof bytes, "%zu", limit + len);
            code = 0;
        } else if (sscanf(line, "reply %31s %d", state, &index) == 2) {
            if (index < 0 || index >= buffers || copy(request, STDOUT_FILENO) ||
                ftruncate(files[index], 0) || lseek(files[index], 0, SEEK_SET) < 0)
                fail("cannot send reply");
            char *text = NULL;
            size_t size = 0;
            ssize_t len = getline(&text, &size, stdin);
            if (ferror(stdin) || (len >= 0 && write(files[index], text, len) != len))
                fail("cannot read input");
            free(text);
            code = len < 0;
        } else if (fields >= 2) {
            deadline = fields == 3 ? milliseconds() + timeout : 0;
            driver[14] = phase;
            code = 0;
        } else if (sscanf(line, "stage %31s %d", state, &index) == 2) {
            if (index < 2 || index >= argc) fail("invalid destination");
            int supplied = sscanf(line, "stage %*s %*d %d", &other) == 1;
            if (supplied && (other < 2 || other >= argc)) fail("invalid stage program");
            code = stage(root, argv[index], request, files[9], supplied ? argv[other] : NULL);
        } else if (sscanf(line, "newFile %31s %d %d", state, &index, &other) == 3) {
            if (index < 2 || index >= argc || other < 0 || other >= buffers)
                fail("invalid file destination");
            code = write_file(argv[index], -1, files[other]);
        } else if (sscanf(line, "rememberSource %31s", state) == 1) {
            struct reviewed_source *item = malloc(sizeof *item + strlen(current) + 1);
            if (!item) fail("cannot remember source");
            item->snapshot = memfd_create("source", MFD_CLOEXEC);
            if (item->snapshot < 0 || lseek(files[0], 0, SEEK_SET) < 0 || copy(files[0], item->snapshot))
                fail("cannot take source snapshot");
            strcpy(item->path, current);
            item->next = NULL;
            *tail = item;
            tail = &item->next;
            code = 0;
        } else if (sscanf(line, "prepareProducts %31s %d", state, &index) == 2) {
            if (index < 2 || index >= argc || *staging) fail("invalid output directory");
            code = prepare_products(argv[index], products);
            if (reviewed && selected) {
                rewind(selected);
                pending = reviewed;
            }
        } else if (sscanf(line, "commitProducts %31s %d", state, &index) == 2) {
            if (index < 2 || index >= argc || !*products) fail("invalid output directory");
            code = pending != NULL;
            for (struct reviewed_source *item = reviewed; item && !code; item = item->next) {
                if (!unchanged(item->path, item->snapshot)) {
                    size_t prefix = strlen(dir);
                    if (ftruncate(files[9], 0) || lseek(files[9], 0, SEEK_SET) < 0 ||
                        dprintf(files[9], "%s\n", item->path + prefix + (prefix > 1)) < 0)
                        fail("cannot report changed source");
                    code = 1;
                }
            }
            if (!code && renameat2(AT_FDCWD, products, AT_FDCWD, argv[index], RENAME_NOREPLACE)) code = 2;
        } else if (sscanf(line, "product %31s %d %d %n", state, &index, &other, &offset) == 3) {
            if (!*products || index < 0 || index >= argc || other < 0 || other >= buffers)
                fail("invalid product request");
            char input[PATH_MAX], baseline[PATH_MAX], dest[PATH_MAX];
            const char *suffix = index ? "" : current + strlen(dir);
            if (snprintf(input, sizeof input, "%s/source.gilt", staging) >= (int)sizeof input ||
                snprintf(baseline, sizeof baseline, "%s/baseline.json", staging) >= (int)sizeof baseline ||
                snprintf(dest, sizeof dest, "%s%s%s", products, *suffix && *suffix != '/' ? "/" : "", suffix) >= (int)sizeof dest)
                fail("product path too long");
            for (char *p = dest + strlen(products); *p; p++) {
                if (*p != '/') continue;
                *p = 0;
                if (mkdir(dest, 0700) && errno != EEXIST) fail("cannot create product directory");
                *p = '/';
            }
            char *args[32] = {"gilt-driver", "build", input, "--baseline", index ? argv[index] : baseline,
                              "--out", dest, "--json"};
            int n = 8;
            for (char *s = strtok(line + offset, " "); s; s = strtok(NULL, " ")) {
                int option;
                if (n >= 31 || sscanf(s, "%d", &option) != 1 || option < 2 || option >= argc)
                    fail("invalid product option");
                args[n++] = argv[option];
            }
            struct stat a, b;
            code = 2;
            if (ftruncate(files[other], 0)) fail("cannot reset product report");
            if (reviewed && (!pending || strcmp(pending->path, current) || compare(pending->snapshot, files[0]))) {
                code = 1;
            } else if ((!index || (!stat(current, &a) && !lstat(argv[index], &b) && S_ISREG(b.st_mode) &&
                            (a.st_dev != b.st_dev || a.st_ino != b.st_ino))) &&
                !write_file(input, -1, files[0]) && (index || !write_file(baseline, -1, files[33])))
                code = run(root, args, files[other], 0, deadline);
            if (pending) pending = pending->next;
            unlink(input);
            unlink(baseline);
        } else if (sscanf(line, "linkDLL %31s %d", state, &index) == 2) {
            if (index < 2 || index >= argc) fail("invalid DLL destination");
            code = link_dll(argv[index], files[19], files[18], files[20], files[9]);
        } else if (sscanf(line, "publish %31s %d %n", state, &index, &offset) == 2) {
            if (index < 2 || index >= argc) fail("invalid destination");
            int inputs[buffers], n = 0;
            char *names[buffers];
            for (char *s = strtok(line + offset, " "); s; s = strtok(NULL, " ")) {
                if (n >= buffers || sscanf(s, "%d", &other) != 1 || other < 0 || other >= buffers)
                    fail("invalid artifact");
                inputs[n] = files[other];
                names[n] = strtok(NULL, " ");
                if (!names[n] || strchr(names[n], '/')) fail("invalid artifact name");
                n++;
            }
            code = publish(argv[index], inputs, names, n);
        } else if (sscanf(line, "macho %31s %d %d %d %d %63s %n", state, &index, &other,
                          &cpu, &kind, name, &offset) == 6 ||
                   sscanf(line, "produce %31s %d %d %u %63s %n", state,
                          &index, &other, &timeout, name, &offset) == 5 ||
                   sscanf(line, "inspect %31s %d %d %u %d %d %63s %n", state, &index, &other,
                          &timeout, &artifact, &inspection_path, name, &offset) == 7 ||
                   sscanf(line, "external %31s %d %d %u %63s %n", state,
                          &index, &other, &timeout, name, &offset) == 5 ||
                   sscanf(line, "execute %31s %d %d %u %d %63s %n", state, &index, &other,
                          &timeout, &artifact, name, &offset) == 6) {
            if (index < 0 || index >= buffers || other < 0 || other >= buffers || index == other ||
                artifact < -1 || artifact >= buffers || ftruncate(files[other], 0) ||
                lseek(files[other], 0, SEEK_SET) < 0) fail("invalid external command");
            char *args[20] = {0};
            char values[20][PATH_MAX + 80];
            int i = 0;
            for (char *s = strtok(line + offset, " "); s; s = strtok(NULL, " ")) {
                if (i == 19) fail("too many arguments");
                if (!strcmp(s, "@input")) s = input_path;
                else if (!strcmp(s, "@artifact") && artifact >= 0) s = artifact_path;
                else if (*s == '$') {
                    int slot;
                    if (sscanf(s+1, "%d", &slot) != 1 || slot < 0 || slot >= buffers)
                        fail("invalid argument buffer");
                    ssize_t len = pread(files[slot], values[i], sizeof values[i], 0);
                    if (len <= 1 || len >= (ssize_t)sizeof values[i] ||
                        values[i][len-1] != '\n' || memchr(values[i], 0, len) ||
                        memchr(values[i], '\n', len-1)) fail("invalid external argument");
                    values[i][len-1] = 0;
                    s = values[i];
                }
                args[i++] = s;
            }
            if (!i) fail("missing command");
            char *tool = strcmp(name, "-") ? getenv(name) : NULL;
            if (tool && *tool) args[0] = tool;
            if (line[0] == 'm') {
                code = link_macho(args, files[index], files[other], request, cpu, kind);
            } else if (line[0] == 'i') {
                if (artifact < 0 || inspection_path < 0 || inspection_path >= buffers ||
                    inspection_path == index || inspection_path == other || inspection_path == artifact)
                    fail("invalid inspection buffers");
                if (ftruncate(files[inspection_path], 0) || lseek(files[inspection_path], 0, SEEK_SET) < 0 ||
                    dprintf(files[inspection_path], "%s\n", artifact_path) < 0)
                    fail("cannot store inspection path");
                int input = open(paths[index], O_RDONLY | O_CLOEXEC);
                int executable = open(paths[artifact], O_RDONLY | O_CLOEXEC);
                if (input < 0 || executable < 0) fail("cannot open inspection inputs");
                if (!tool || *tool != '/') code = 127;
                else if (!timeout) code = 124;
                else code = external(args, input, files[other], timeout, executable, 0);
                close(input);
                close(executable);
            } else {
                code = external(args, files[index], files[other], timeout * 1000,
                                artifact < 0 ? -1 : files[artifact], !strncmp(line, "produce ", 8));
            }
        } else if (sscanf(line, "digests %31s %d %n", state, &other, &offset) == 2) {
            if (other < 0 || other >= buffers ||
                ftruncate(files[other], 0) || lseek(files[other], 0, SEEK_SET) < 0)
                fail("invalid digest request");
            char hash[PATH_MAX];
            char *args[] = {hash, "-", NULL};
            code = find_tool("sha256sum", NULL, hash) ? 0 : 127;
            for (char *s = strtok(line + offset, " "); s; s = strtok(NULL, " ")) {
                if (code) break;
                if (sscanf(s, "%d", &index) != 1 || index < 0 || index >= buffers || index == other)
                    fail("invalid digest input");
                long long remaining = deadline ? deadline - milliseconds() : 10000;
                if (remaining <= 0) break;
                code = external(args, files[index], files[other], remaining < 10000 ? remaining : 10000, -1, 0);
            }
            struct timespec now;
            if (clock_gettime(CLOCK_MONOTONIC, &now)) fail("cannot read clock");
            snprintf(elapsed, sizeof elapsed, "%lld", (long long)(now.tv_sec - started.tv_sec) * 1000 +
                     (now.tv_nsec - started.tv_nsec) / 1000000);
            driver[13] = elapsed;
        } else if (sscanf(line, "resource %31s %d %63s", state, &index, name) == 3) {
            char path[PATH_MAX];
            if (index < 0 || index >= buffers ||
                snprintf(path, sizeof path, "%s/%s", root, name) >= (int)sizeof path)
                fail("invalid resource");
            code = load(path, files[index]);
        } else if (sscanf(line, "review %31s %d %d", state, &index, &other) == 3) {
            if (index < 2 || index >= argc || other < 0 || other >= buffers)
                fail("invalid review request");
            int flags = O_RDONLY | O_NONBLOCK | O_NOFOLLOW;
            int candidate = open(source, flags);
            int baseline = open(argv[index], flags);
            struct stat a, b;
            code = 2;
            if (candidate >= 0 && !fstat(candidate, &a) && S_ISREG(a.st_mode)) {
                code = 3;
                if (baseline >= 0 && !fstat(baseline, &b) && S_ISREG(b.st_mode) &&
                    (a.st_dev != b.st_dev || a.st_ino != b.st_ino) &&
                    !copy(baseline, files[other]))
                    code = copy(candidate, files[0]) ? 2 : 0;
            }
            if (candidate >= 0) close(candidate);
            if (baseline >= 0) close(baseline);
        } else if (sscanf(line, "ancestors %31s %d %31s %31s", state, &index, manifest, boundary) == 4) {
            if (index < 0 || index >= argc) fail("invalid path argument");
            code = ancestors(index ? argv[index] : ".", manifest, boundary, selection, parent, files[1]);
        } else if (sscanf(line, "manifest %31s %d %d", state, &index, &other) == 3) {
            ssize_t len = pread(files[2], dir, sizeof dir, 0);
            if (len < 0 || len == sizeof dir) fail("cannot read project path");
            if (len) dir[len-1] = 0;
            else strcpy(dir, parent);
            struct stat st;
            if (stat(selection, &st)) fail("cannot stat selection");
            int file = S_ISREG(st.st_mode);
            driver[13] = file ? "1" : "0";
            if (dprintf(files[8], "%s\n", index ? selection : dir) < 0)
                fail("cannot store selection");
            if (file && !other && dprintf(files[3], "%s\n", selection) < 0) fail("cannot store file");
            code = 0;
            if (!len) code = file ? 4 : 2;
            else {
                char path[PATH_MAX];
                if (snprintf(path, sizeof path, "%s/%s", dir, manifest) >= (int)sizeof path ||
                    load(path, files[0])) code = 3;
            }
        } else if (sscanf(line, "collect %31s", state) == 1) {
            code = collect(dir, paths[2], files[3]);
        } else if (sscanf(line, "next %31s", state) == 1) {
            if (!selected) selected = fopen(paths[4], "r");
            if (!selected) fail("cannot read selection");
            char path[PATH_MAX];
            if (!fgets(path, sizeof path, selected)) code = ferror(selected) ? 3 : 1;
            else {
                size_t prefix = strlen(dir);
                if (!strchr(path, '\n') || strncmp(path, dir, prefix) ||
                    (prefix > 1 && path[prefix] != '/')) fail("invalid selection");
                path[strcspn(path, "\n")] = 0;
                strcpy(current, path);
                if (ftruncate(files[9], 0) || lseek(files[9], 0, SEEK_SET) < 0 ||
                    dprintf(files[9], "%s\n", path + prefix + (prefix > 1)) < 0)
                    fail("cannot store source path");
                code = load(path, files[0]);
                if (!code) code = source_size(files[0], bytes, sizeof bytes);
            }
        } else if (sscanf(line, "separateArgument %31s %d", state, &index) == 2) {
            if (index < 2 || index >= argc) fail("invalid example argument");
            struct stat a, b;
            code = 2;
            if (!stat(current, &a) && !lstat(argv[index], &b) && S_ISREG(b.st_mode) &&
                (a.st_dev != b.st_dev || a.st_ino != b.st_ino))
                code = load(argv[index], files[0]);
        } else if (sscanf(line, "separate %31s %d", state, &index) == 2 ||
                   sscanf(line, "relative %31s %d", state, &index) == 2) {
            if (index < 0 || index >= buffers) fail("invalid path buffer");
            char name[PATH_MAX], path[PATH_MAX], resolved[PATH_MAX];
            ssize_t len = pread(files[index], name, sizeof name, 0);
            if (len <= 1 || len >= (ssize_t)sizeof name || name[len-1] != '\n') fail("invalid path");
            name[len-1] = 0;
            struct stat a, b;
            code = 2;
            if (snprintf(path, sizeof path, "%s/%s", dir, name) < (int)sizeof path &&
                realpath(path, resolved) && !strcmp(path, resolved) &&
                (line[0] == 'r' || (!stat(current, &a) && !stat(path, &b) &&
                (a.st_dev != b.st_dev || a.st_ino != b.st_ino))))
                code = load(path, files[0]);
        } else if (!strncmp(line, "snapshot ", 9)) {
            char folder[32], name[32];
            if (sscanf(line, "snapshot %31s %31s %31s %d", state, folder, name, &index) != 4 ||
                index < 0 || index >= buffers) fail("invalid snapshot request");
            code = snapshot(dir, folder, name, paths[20], files[19], index ? files[index] : -1,
                            manifest, files[21]);
        } else if (sscanf(line, "create %31s %d", state, &index) == 2) {
            if (index < 0 || index >= argc) fail("invalid path argument");
            code = create_tree(index ? argv[index] : ".", request, files[9]);
        } else if (sscanf(line, "sameExecutable %31s %63s", state, variable) == 2) {
            const char *path = getenv(variable);
            code = 0;
            if (path) {
                int fd = *path == '/' ? open(path, O_RDONLY | O_NONBLOCK) : -1;
                int self = open("/proc/self/exe", O_RDONLY);
                struct stat st;
                code = fd < 0 || self < 0 || fstat(fd, &st) || !S_ISREG(st.st_mode) ||
                       faccessat(fd, "", X_OK, AT_EMPTY_PATH | AT_EACCESS) || compare(fd, self);
                if (fd >= 0) close(fd);
                if (self >= 0) close(self);
            }
        } else if (sscanf(line, "tools %31s %d", state, &index) == 2) {
            if (index < 0 || index >= buffers || ftruncate(files[index], 0) ||
                lseek(files[index], 0, SEEK_SET) < 0) fail("invalid tool buffer");
            FILE *list = fdopen(dup(request), "r");
            if (!list) fail("cannot read tool list");
            while (fscanf(list, "%63s %63s", variable, name) == 2) {
                const char *value = strcmp(variable, "-") ? getenv(variable) : NULL;
                if (!value || !*value) value = name;
                if (strchr(value, '\n') || dprintf(files[index], "%d%s\n", executable(value), value) < 0)
                    fail("cannot report tool");
            }
            if (ferror(list)) fail("cannot read tool list");
            fclose(list);
            code = 0;
        } else if (sscanf(line, "environment %31s %d %63s", state, &index, variable) == 3) {
            if (index < 0 || index >= buffers) fail("invalid environment request");
            const char *value = getenv(variable);
            if (value && !strchr(value, '\n') && dprintf(files[index], "%s\n", value) < 0)
                fail("cannot store environment");
            code = 0;
        } else if (sscanf(line, "distinct %31s %d %d", state, &index, &other) == 3) {
            if (index < 2 || index >= argc || other < 2 || other >= argc)
                fail("invalid path comparison");
            struct stat a, b;
            code = stat(argv[index], &a) || stat(argv[other], &b) ||
                   (a.st_dev == b.st_dev && a.st_ino == b.st_ino);
        } else if (sscanf(line, "load %31s %d %d %zu", state, &index, &other, &limit) == 4) {
            if (index < 2 || index >= argc || other < 0 || other >= buffers)
                fail("invalid input request");
            code = load_limit(argv[index], files[other], limit ? limit : (size_t)-1);
            struct stat st;
            if (!code && fstat(files[other], &st)) code = 3;
            if (!code) snprintf(bytes, sizeof bytes, "%lld", (long long)st.st_size);
        } else if (sscanf(line, "store %31s %d", state, &index) == 2) {
            if (index < 0 || index >= buffers || ftruncate(files[index], 0) ||
                lseek(files[index], 0, SEEK_SET) < 0 || copy(request, files[index]))
                fail("cannot store data");
            code = index == 0 ? source_size(files[index], bytes, sizeof bytes) : 0;
        } else if (sscanf(line, "assign %31s %d %d", state, &index, &other) == 3 ||
                   sscanf(line, "extend %31s %d %d", state, &index, &other) == 3) {
            if (index < 0 || index >= buffers || other < 0 || other >= buffers || index == other ||
                (line[0] == 'a' && ftruncate(files[index], 0)) ||
                lseek(files[index], 0, SEEK_END) < 0 || lseek(files[other], 0, SEEK_SET) < 0 ||
                copy(files[other], files[index])) fail("cannot append data");
            code = 0;
        } else if (sscanf(line, "append %31s", state) == 1) {
            if (sscanf(line, "append %*s %d", &index) == 1 && strcmp(driver[14], "3"))
                driver[14] = index == 3 ? "3" : index ? "1" : "0";
            if (copy(request, files[6])) fail("cannot append result");
            code = 0;
        } else if (regular || sscanf(line, "copy %31s", state) == 1) {
            int fd = open(source, O_RDONLY | (regular ? O_NOFOLLOW | O_NONBLOCK : 0));
            struct stat st;
            code = fd < 0 || (regular && (fstat(fd, &st) || !S_ISREG(st.st_mode))) ||
                   copy(fd, files[0]) ? 2 : 0;
            if (fd >= 0) close(fd);
            if (!code) code = source_size(files[0], bytes, sizeof bytes);
        } else if (sscanf(line, "remember %31s %d %63s", state, &index, name) == 3 ||
                   sscanf(line, "matches %31s %d %63s", state, &index, name) == 3) {
            if (index < 0 || index >= buffers) fail("invalid record buffer");
            off_t size = lseek(files[index], 0, SEEK_END);
            if (size < 0) fail("cannot measure record");
            code = 0;
            if (line[0] == 'r') {
                struct record *item = malloc(sizeof *item + size);
                if (!item || pread(files[index], item->data, size, 0) != size)
                    fail("cannot save record");
                strcpy(item->key, name);
                item->size = size;
                item->next = records;
                records = item;
            } else {
                struct record *item = records;
                while (item && strcmp(item->key, name)) item = item->next;
                code = !item || item->size != (size_t)size;
                for (off_t pos = 0; !code && pos < size;) {
                    char chunk[16384];
                    ssize_t n = pread(files[index], chunk, sizeof chunk, pos);
                    if (n <= 0) fail("cannot read record");
                    code = memcmp(chunk, item->data + pos, n) != 0;
                    pos += n;
                }
            }
        } else if (sscanf(line, "compare %31s %d %d", state, &index, &other) == 3) {
            if (index < 0 || index >= buffers || other < 0 || other >= buffers)
                fail("invalid comparison");
            code = compare(files[index], files[other]);
        } else if (sscanf(line, "compare %31s", state) == 1) {
            code = compare(files[0], files[3]);
        } else if (sscanf(line, "replace %31s", state) == 1) {
            code = write_file(source, files[0], files[3]);
        } else {
            int slot;
            unsigned seconds;
            if (sscanf(line, "run %31s %d %u %n", state, &slot, &seconds, &offset) != 3 ||
                slot < 1 || slot >= buffers) fail("invalid process request");
            char *args[24] = {0};
            char literal[256];
            int i = 0;
            for (char *s = strtok(line + offset, " "); s; s = strtok(NULL, " ")) {
                if (i == 23) fail("too many tool arguments");
                if (!strcmp(s, "@")) {
                    ssize_t len = read(request, literal, sizeof literal);
                    if (len < 0 || len >= (ssize_t)sizeof literal) fail("invalid literal");
                    literal[len] = 0;
                    s = literal;
                } else if (*s == '$') {
                    if (sscanf(s+1, "%d", &index) != 1 || index < 0 || index >= buffers)
                        fail("invalid buffer");
                    s = paths[index];
                }
                args[i++] = s;
            }
            if (!i) fail("missing tool name");
            code = run(root, args, files[slot], seconds, deadline);
            if (!code && !strcmp(program, "editor") && !strcmp(state, "publish")) {
                char node[PATH_MAX], runner[PATH_MAX];
                if (find_tool("node", getenv("PATH"), node) &&
                    snprintf(runner, sizeof runner, "%s/application.mjs", root) < (int)sizeof runner) {
                    char *check[] = {"node", runner, "bindings", paths[10], paths[0], paths[1], paths[2], NULL};
                    code = run(root, check, files[slot], 5, 0) == 1;
                }
            }
        }
        snprintf(status, sizeof status, "%d", code);
    }
}
