// ES5. Page-level optimistic concurrency. Only layout entries ever leave local storage.
(function () {
  "use strict";
  window.TabletSync = function (api, designer, idle, changed, status, laptop) {
    var prefix = laptop ? "laptop." : "",
      base = laptop ? "dd.laptop." : "dd.tablet.";
    var book = {},
      pending = {},
      sending = {},
      revision = -1,
      working = false,
      started = false,
      stopped = false,
      write = false,
      issue = "",
      timer;
    function report(s) {
      if (status.textContent !== s) status.textContent = s;
    }
    function queue(key, value) {
      if (!write) return;
      pending[key] = JSON.parse(JSON.stringify(value));
      report("Saving…");
      pump();
    }
    var migrated = false;
    function migrate() {
      if (designer || !write || migrated) return;
      migrated = true;
      try {
        for (var i = 0; i < localStorage.length; i++) {
          var name = localStorage.key(i);
          if (name.indexOf(base) !== 0) continue;
          var k = prefix + name.slice(base.length);
          if (
            book[k] ||
            !(
              /\.(Flight|SCM|NAV|Scan|Hauling|Mining|Salvage|Systems|On foot|Emotes)$/.test(
                k
              ) || /^use\./.test(k.slice(prefix.length))
            )
          )
            continue;
          var v = JSON.parse(localStorage.getItem(name));
          if (Array.isArray(v) || typeof v === "boolean") pending[k] = v;
        }
      } catch (ignore) {}
    }
    function later(ms) {
      clearTimeout(timer);
      if (!stopped) timer = setTimeout(pump, ms);
    }
    function pump() {
      if (working || stopped || !started) return;
      var key = Object.keys(pending)[0],
        entry = book[key];
      if (key) {
        var data = pending[key];
        sending[key] = data;
        delete pending[key];
        working = true;
        api(
          "/api/tablet",
          { key: key, revision: entry ? entry.revision : 0, value: data },
          function (code, res) {
            working = false;
            delete sending[key];
            if (code === 200) {
              if (res.revision === revision + 1) revision = res.revision;
              book[key] = { value: data, revision: res.revision };
              issue = "";
              report(
                designer
                  ? "Saved on PC"
                  : laptop
                    ? "Laptop synced"
                    : "Saved · iPad"
              );
            } else if (code === 0 || code >= 500) {
              if (!(key in pending)) pending[key] = data;
              report("Offline · retrying");
              later(3000);
              return;
            } else {
              delete pending[key];
              revision = -1;
              issue =
                code === 409
                  ? "Conflict · reload latest"
                  : "Sync rejected · reload";
              report(issue);
            }
            later(0);
          }
        );
        return;
      }
      if (revision >= 0 && !idle()) {
        later(500);
        return;
      }
      working = true;
      api(
        "/api/tablet" + (revision < 0 ? "" : "?since=" + revision),
        null,
        function (code, res) {
          working = false;
          if (
            code === 200 &&
            (revision < 0 || idle()) &&
            !Object.keys(pending).length
          ) {
            var first = revision < 0;
            book = res.entries;
            revision = res.revision;
            if (first) migrate();
            report(
              issue ||
                (write
                  ? designer
                    ? "Saved on PC"
                    : laptop
                      ? "Laptop synced"
                      : "iPad synced"
                  : "View only")
            );
            changed();
          } else if (code !== 204 && code !== 200) report("Sync offline");
          else if (code === 204 && !issue)
            report(
              write
                ? designer
                  ? "Saved on PC"
                  : laptop
                    ? "Laptop synced"
                    : "iPad synced"
                : "View only"
            );
          later(Object.keys(pending).length ? 0 : 1500);
        }
      );
    }
    return {
      start: function (control) {
        write = control;
        if (started && revision >= 0 && write && !migrated && !designer) {
          migrate();
          pump();
        }
        if (!started) {
          started = true;
          report("Connecting…");
          pump();
        }
      },
      ready: function () {
        return revision >= 0;
      },
      read: function (k, fallback) {
        k = prefix + k;
        return k in pending
          ? pending[k]
          : k in sending
            ? sending[k]
            : book[k]
              ? book[k].value
              : fallback;
      },
      models: function () {
        return Object.keys(book)
          .filter(function (k) {
            return k.indexOf(prefix + "use.") === 0;
          })
          .map(function (k) {
            return k.slice(prefix.length + 4);
          });
      },
      save: function (k, value) {
        queue(prefix + k, value);
      },
      stop: function () {
        stopped = true;
        clearTimeout(timer);
      },
    };
  };
})();
