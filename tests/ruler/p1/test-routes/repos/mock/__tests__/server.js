// A mock of an orders service, served from a directory of tests, with its own router in the shape
// of Express: the repository installs nothing.
const http = require("node:http");

// The router comes from `express.Router`, a member set below, so that what `app` holds is the
// result of that call. A function of this file is followed into what it returns.
function express() {
  return express.Router();
}

function createRouter() {
  const handlers = {};
  return {
    get(path, handler) {
      handlers[path] = handler;
    },
    listen(port) {
      const answer = (req, res) => {
        const handler = req.method === "GET" && handlers[req.url.split("?")[0]];
        if (handler) return handler(req, res);
        res.writeHead(404).end();
      };
      http.createServer(answer).listen(port, "127.0.0.1");
    },
  };
}

Object.assign(express, { Router: createRouter });

const app = express();

app.get("/orders", (req, res) => {
  res.setHeader("Content-Type", "application/json");
  res.end("[]");
});

app.listen(process.env.PORT);
