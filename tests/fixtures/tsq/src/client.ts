import { API_BASE } from "./config";
import { ROOT_PATH } from "@lib/paths";
import { ghostBase } from "@ghost/never-declared";

export const url = API_BASE + ROOT_PATH;
export const other = ghostBase + "/x";
