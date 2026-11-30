import express from 'express';
import { make } from './factories';

const app = express();
app.get('/jobs', make({url: process.env.TASK_URL}));
app.get('/tasks', (req, res) => res.json([]));
