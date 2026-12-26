import copy
import unittest
from model_transport import extract_response, sum_usage


class AccountingTests(unittest.TestCase):
    def setUp(self):
        self.model = {"providerID": "openai", "id": "fixed-model", "variant": "medium"}
        self.message = {
            "id": "message", "model": self.model, "finish": "stop",
            "content": [{"type": "text", "text": '{"body":"x"}'},
                        {"type": "reasoning", "text": "private", "state": {"secret": "private"}}],
            "tokens": {"input": 100, "output": 20, "reasoning": 10, "cache": {"read": 50, "write": 0}},
            "cost": 0,
        }

    def test_keeps_components_separate_and_excludes_provider_state(self):
        response = extract_response([self.message], self.model)
        self.assertEqual(response["usage"], self.message["tokens"])
        self.assertNotIn("private", str(response))
        self.assertNotIn("content", response)
        self.assertEqual(sum_usage([response, response])["cache"]["read"], 100)
        self.assertEqual(sum_usage([response, response])["reasoning"], 20)

    def test_missing_usage_and_extra_steps_are_not_silently_scored(self):
        with self.assertRaises(RuntimeError):
            extract_response([self.message, self.message], self.model)
        del self.message["tokens"]
        with self.assertRaises(RuntimeError):
            extract_response([self.message], self.model)

    def test_tools_wrong_models_invalid_usage_and_incomplete_answers_fail(self):
        variants = []
        for key, value in [("finish", "length"), ("model", {}), ("error", {"message": "failed"})]:
            message = copy.deepcopy(self.message)
            message[key] = value
            variants.append(message)
        message = copy.deepcopy(self.message)
        message["content"].append({"type": "tool"})
        variants.append(message)
        message = copy.deepcopy(self.message)
        message["tokens"]["input"] = -1
        variants.append(message)
        for message in variants:
            with self.assertRaises(RuntimeError):
                extract_response([message], self.model)


if __name__ == "__main__":
    unittest.main()
